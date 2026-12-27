//! The two apps, served by the program that tests them.

use crate::support::act;
use openrunic_api::testing::start_on;
use openrunic_app_core::testing::Server;
use openrunic_app_core::{App, Person};
use openrunic_browser_tests::{Failure, Page};
use std::error::Error;
use std::sync::Arc;
use tokio::runtime::Runtime;

/// The day of the practice. The test server of an app begins on it at twenty past ten in the morning: some
/// wait, some sit in a room, and the inbox is full.
const CLINIC_DAY: &str = "2026-08-12";

/// What the portal shows its API to say who asks.
pub const PATIENT_TOKEN: &str = "portal-drill-patient";

/// A practice that one test has for itself: the staff app, and behind it the API and a database. Whatever a
/// test does in it is done, and no other test finds it.
pub struct Practice {
    /// The API, for what no screen says.
    pub api: openrunic_api_core::testing::Demo,
    /// The app, whose clock a test can turn.
    pub app: Server,
    address: String,
    /// Where both run. They end with the practice and with the page that shows it, and so do their connections
    /// to the database, which has only so many of them for all the scenes of a day.
    runtime: Arc<Runtime>,
}

impl Practice {
    /// Opens one. Both programs are given these settings, and each takes what it knows.
    pub fn new(settings: &[(&str, &str)]) -> Result<Self, Failure> {
        let runtime = Runtime::new().map_err(|why| Failure::CouldNotRun(why.to_string()))?;
        let given = |name: &str| {
            let (_, value) = settings.iter().find(|(known, _)| *known == name)?;
            Some((*value).to_owned())
        };
        let api = runtime.block_on(async {
            let api = start_on(CLINIC_DAY.parse()?, &given).await?.quietly();
            let address = api.serve().await?;
            Ok((api, address))
        });
        let (api, behind) = api.map_err(|why: Box<dyn Error + Send + Sync>| {
            Failure::CouldNotRun(format!("no practice could be opened: {why}"))
        })?;
        let (app, address) = served(&runtime, openrunic_web::app(), &behind, settings)?;
        Ok(Self {
            api,
            app,
            address,
            runtime: Arc::new(runtime),
        })
    }

    /// Plays an act. When it fails, it says besides what the API was asked for last and how it went.
    pub fn act(
        &self,
        page: &mut Page<'_>,
        name: &str,
        steps: impl FnOnce(&mut Page<'_>) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        act(page, name, steps).map_err(|failure| match failure {
            Failure::Found(what) => {
                let mut asked = self.api.log();
                let asked = asked.split_off(asked.len().saturating_sub(12));
                let asked = asked.join("\n");
                Failure::Found(format!("{what}\n\nThe API was asked last:\n\n{asked}"))
            }
            other => other,
        })
    }

    /// Somebody sits down at the computer, and nobody knows yet who it is.
    pub fn has_a_visitor(&self, page: &mut Page<'_>) -> Result<(), Failure> {
        self.is_shown_on(page, Vec::new())
    }

    /// Somebody of the practice with this role sits down at the computer, and has just signed in.
    pub fn sits_down(&self, page: &mut Page<'_>, role: &str) -> Result<(), Failure> {
        let somebody = self.api.principal(role);
        let person = Person {
            subject: somebody.subject,
            display_name: somebody.name.unwrap_or_default(),
            roles: somebody.roles,
        };
        let cookies = self.app.cookies(person, &format!("token-of-{role}"));
        self.is_shown_on(page, cookies)
    }

    fn is_shown_on(
        &self,
        page: &mut Page<'_>,
        cookies: Vec<(String, String)>,
    ) -> Result<(), Failure> {
        page.needs(Arc::clone(&self.runtime));
        page.belongs_to(&self.address, cookies)
    }
}

/// Serves the portal, which asks the API at this address. Gives the address of the portal, and what the
/// browser of a patient holds who has just signed in to it.
pub fn portal(runtime: &Runtime, api: &str) -> Result<(String, Vec<(String, String)>), Failure> {
    let (app, address) = served(runtime, openrunic_portal::app(), api, &[])?;
    let patient = Person {
        subject: "patient-of-the-drill".to_owned(),
        display_name: "Testina Patientsson".to_owned(),
        roles: vec!["patient-portal".to_owned()],
    };
    Ok((address, app.cookies(patient, PATIENT_TOKEN)))
}

/// Serves an app with this API behind it, as long as the runtime is there, and says at which address.
fn served(
    runtime: &Runtime,
    app: App,
    api: &str,
    settings: &[(&str, &str)],
) -> Result<(Server, String), Failure> {
    let settings = [settings, &[("OPENRUNIC_API_INTERNAL_URL", api)]].concat();
    let app = Server::with(app, &settings);
    match runtime.block_on(app.serve()) {
        Ok(address) => Ok((app, address)),
        Err(why) => Err(Failure::CouldNotRun(format!(
            "an app could not be served: {why}"
        ))),
    }
}
