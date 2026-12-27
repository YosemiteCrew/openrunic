//! Starting the two apps, and being signed in to them.

use openrunic_browser_tests::{
    Browser, Failure, Page, Server, Situation, Start, answers, button, exactly, field, sealed,
};
use serde_json::json;
use std::env;
use std::hash::{BuildHasher, RandomState};
use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, UNIX_EPOCH};

/// What the sessions of a test run are sealed with. It is made up for this run, and so is the practice of the
/// servers that get it.
static STAFF_SEAL: LazyLock<String> = LazyLock::new(made_up);
static PORTAL_SEAL: LazyLock<String> = LazyLock::new(made_up);

/// The setting that seals a session.
const SEAL: &str = "SESSION_COOKIE_SECRET";

/// What the portal shows its API to say who asks.
pub const PATIENT_TOKEN: &str = "portal-drill-patient";

/// Letters that nobody has seen before, as many as the apps ask for.
fn made_up() -> String {
    let some = |_| format!("{:016x}", RandomState::new().hash_one(()));
    (0..4).map(some).collect()
}

/// What nobody may find in what a run leaves behind: the names of settings and their values.
pub fn private() -> Vec<(String, String)> {
    [&STAFF_SEAL, &PORTAL_SEAL]
        .map(|value| (SEAL.to_owned(), value.to_string()))
        .into()
}

/// The port a setting names, or this one if it is not set.
pub fn port_named(setting: &str, otherwise: u16) -> Result<u16, Failure> {
    let Ok(named) = env::var(setting) else {
        return Ok(otherwise);
    };
    let port = named.parse();
    port.map_err(|_| Failure::CouldNotRun(format!("{setting} is no port: {named}")))
}

/// An app that answers, and the one this run started if it did.
pub struct App {
    /// Where it answers.
    pub address: String,
    server: Option<Server>,
}

impl App {
    /// The app that a setting names, or one started on the port another setting names.
    fn new(
        named_by: &str,
        port_named_by: &str,
        port: u16,
        start: impl FnOnce(String, u16) -> Start,
    ) -> Result<Self, Failure> {
        if let Ok(address) = env::var(named_by) {
            let address = address.trim_end_matches('/').to_owned();
            // Every test would fail, and none of them because of a page.
            if !answers(&address) {
                let why = format!("nothing answers at {address}, which {named_by} names");
                return Err(Failure::CouldNotRun(why));
            }
            return Ok(Self {
                address,
                server: None,
            });
        }
        let port = port_named(port_named_by, port)?;
        let address = format!("http://127.0.0.1:{port}");
        let server = Server::start(&start(address.clone(), port))?;
        Ok(Self {
            address,
            server: Some(server),
        })
    }

    /// What it printed, if it belongs to this run.
    pub fn said(&self) -> Option<String> {
        self.server.as_ref().map(Server::said)
    }
}

/// The app for the people who work in the practice.
pub fn staff_app(from: &Path) -> Result<App, Failure> {
    let start = |address, port| start(from, "web", address, port, "mock", &STAFF_SEAL, None);
    App::new("OPENRUNIC_E2E_BASE_URL", "OPENRUNIC_E2E_PORT", 3100, start)
}

/// The portal for patients, which asks the API at this address.
pub fn portal(from: &Path, api: &str) -> Result<App, Failure> {
    let start = |address, port| {
        start(
            from,
            "portal",
            address,
            port,
            "live",
            &PORTAL_SEAL,
            Some(api),
        )
    };
    App::new(
        "OPENRUNIC_PORTAL_E2E_BASE_URL",
        "OPENRUNIC_PORTAL_E2E_PORT",
        3300,
        start,
    )
}

fn start(
    from: &Path,
    name: &str,
    address: String,
    port: u16,
    mode: &str,
    seal: &str,
    api: Option<&str>,
) -> Start {
    let port = port.to_string();
    let arguments = ["--filter", name, "run", "start", "--port", &port];
    let settings = [
        ("NEXT_PUBLIC_API_MODE", Some(mode)),
        (SEAL, Some(seal)),
        ("OPENRUNIC_API_URL", api),
    ];
    Start {
        name: name.to_owned(),
        program: "pnpm".to_owned(),
        arguments: arguments.map(str::to_owned).into(),
        folder: from.to_owned(),
        settings: settings
            .into_iter()
            .filter_map(|(name, value)| Some((name.to_owned(), value?.to_owned())))
            .collect(),
        address,
        patience: Duration::from_secs(120),
    }
}

/// A clinician of the invented practice who has just signed in, at a window of this size.
pub fn clinician(browser: &mut Browser, app: &App, size: (u32, u32)) -> Result<Situation, Failure> {
    let through_the_door = at_the_door(browser, app, |page| page.press(&button("Adaeze Okafor")));
    if let Some(cookies) = through_the_door? {
        return Ok(signed_in(app, size, cookies));
    }
    let now = now();
    // Whatever this person does is written down under this subject, so it is the one the practice knows.
    let session = json!({
        "token": "dev-clinician-a",
        "identity": {
            "subject": "01890000-0000-7000-8000-000000000101",
            "displayName": "Dr. Adaeze Okafor",
            "roles": ["clinician"],
        },
        "issuedAt": now,
        "lastSeenAt": now,
    });
    let session = ("or_session".to_owned(), sealed(&STAFF_SEAL, &session)?);
    Ok(signed_in(app, size, vec![session]))
}

/// A patient who has just signed in.
pub fn patient(browser: &mut Browser, app: &App, size: (u32, u32)) -> Result<Situation, Failure> {
    let through_the_door = at_the_door(browser, app, |page| {
        page.fill(&field("Access token"), PATIENT_TOKEN)?;
        page.press(&button(exactly("Sign in")))
    });
    if let Some(cookies) = through_the_door? {
        return Ok(signed_in(app, size, cookies));
    }
    let now = now();
    let session = json!({ "token": PATIENT_TOKEN, "issuedAt": now, "lastSeenAt": now });
    let session = (
        "or_portal_session".to_owned(),
        sealed(&PORTAL_SEAL, &session)?,
    );
    Ok(signed_in(app, size, vec![session]))
}

/// Has somebody sign in where everybody does, if `OPENRUNIC_E2E_SIGN_IN` asks for it, and gives what
/// their browser holds from then on. That is the way into an app that seals its sessions in another way
/// than [`sealed`], or that this run did not start.
fn at_the_door(
    browser: &mut Browser,
    app: &App,
    sign_in: impl FnOnce(&mut Page<'_>) -> Result<(), Failure>,
) -> Result<Option<Vec<(String, String)>>, Failure> {
    match env::var("OPENRUNIC_E2E_SIGN_IN").as_deref() {
        Err(_) => return Ok(None),
        Ok("page") => {}
        Ok(other) => {
            return Err(Failure::CouldNotRun(format!(
                "OPENRUNIC_E2E_SIGN_IN is {other}, and page is all it can be"
            )));
        }
    }
    let mut page = browser.open(&Situation {
        address: app.address.clone(),
        ..Situation::default()
    })?;
    page.open("/sign-in")?;
    sign_in(&mut page)?;
    page.wait_until("be signed in", |page| {
        Ok(!page.address()?.contains("/sign-in"))
    })?;
    page.cookies().map(Some)
}

fn signed_in(app: &App, size: (u32, u32), cookies: Vec<(String, String)>) -> Situation {
    Situation {
        address: app.address.clone(),
        size,
        // With this the design system shows every change at once, so nothing is looked at while it is
        // still moving.
        reduced_motion: true,
        cookies,
        ..Situation::default()
    }
}

/// The milliseconds since 1970, which is how the apps count. A session is good for a while from then
/// on, so it is made anew for each run.
fn now() -> u64 {
    let now = UNIX_EPOCH.elapsed().unwrap_or_default();
    u64::try_from(now.as_millis()).unwrap_or_default()
}
