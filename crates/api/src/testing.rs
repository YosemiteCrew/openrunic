//! The whole API for a test: every route, on a copy of the demo practice that belongs to that test alone.

use std::{error::Error, sync::Arc};

use openrunic_api_core::{
    Log, Route,
    settings::{Settings, Variables},
    testing::Demo,
};
use openrunic_schema::Day;

use crate::Api;

/// What went wrong with a test before it could test anything.
type Failed = Box<dyn Error + Send + Sync>;

/// Finds a setting by its name.
type Source<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The API as somebody has it who works on the software: every route, with the demo vendors for
/// prescriptions and video, and without an assistant.
///
/// What it gives is in the documentation of [`Demo`]: people who ask, the rows behind the API, and
/// [`serve`](Demo::serve) for a test that talks to it over the network.
///
/// ```no_run
/// # async fn test() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
/// let api = openrunic_api::testing::start().await?;
/// let desk = api.signed_in_as("front-desk");
/// assert_eq!(desk.get("/bff/v0/patients").await.status, 200);
///
/// let address = api.serve().await?; // http://127.0.0.1:…, with the token `token-of-front-desk`
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// When there is no Postgres for tests.
pub async fn start() -> Result<Demo, Failed> {
    start_with(&|_| None).await
}

/// The same with some settings, such as those of an assistant.
///
/// # Errors
///
/// Like [`start`], and when something is wrong with the settings.
pub async fn start_with(source: Source<'_>) -> Result<Demo, Failed> {
    begin(source, None).await
}

/// The same in the middle of the clinic day that is given: some wait, some sit in a room, and the inbox is
/// full. The tests of the pages know it on 12 August 2026.
///
/// # Errors
///
/// Like [`start_with`].
pub async fn start_on(today: Day, source: Source<'_>) -> Result<Demo, Failed> {
    begin(source, Some(today)).await
}

async fn begin(source: Source<'_>, today: Option<Day>) -> Result<Demo, Failed> {
    let mut api = api(source).await?;
    let routes = std::mem::take(&mut api.routes);
    let demo = match today {
        None => Demo::new(routes).await,
        Some(today) => Demo::on(today, routes).await,
    }?;
    api.open(demo.router());
    Ok(demo)
}

/// The practice of this test once more, with a server of its own that finds the database at another address, such as one
/// that a test can take away.
///
/// # Errors
///
/// Like [`start_with`], and when this is no address of a database.
pub async fn start_again(demo: &Demo, address: &str, source: Source<'_>) -> Result<Demo, Failed> {
    let mut api = api(source).await?;
    let demo = demo
        .reaching(address, std::mem::take(&mut api.routes))
        .await?;
    api.open(demo.router());
    Ok(demo)
}

/// Only the routes, for a test that puts them on a practice by itself.
///
/// # Errors
///
/// When a demo vendor cannot be started.
pub async fn routes() -> Result<Vec<Route>, Failed> {
    Ok(api(&|_| None).await?.routes)
}

async fn api(source: Source<'_>) -> Result<Api, Failed> {
    let log: Log = Arc::new(|line| eprintln!("{line}"));
    let known = |name: &str| {
        source(name).or_else(|| match name {
            "OPENRUNIC_ENV" => Some("development".to_owned()),
            // The practice has its own, and this one is never asked.
            "DATABASE_URL" => Some("postgres://nowhere.invalid/".to_owned()),
            _ => None,
        })
    };
    let mut variables = Variables::new(known);
    let settings = Settings::read(&mut variables);
    variables.finish()?;
    Ok(Api::new(&settings, known, &log).await?)
}
