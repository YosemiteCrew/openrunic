//! Searching and reading, the same for every kind of resource.

use openrunic_api_core::{
    Caller, Id, Kind, Method, Problem, Response, Route,
    axum::{extract::RawQuery, http::Uri},
    content, needs,
    scope::{Interaction, granted},
    signed_in,
};
use openrunic_fhir::searchset;
use openrunic_schema::json;
use serde_json::{Value, json};

use crate::{
    here::Here,
    path,
    resource::{Parts, Records, Resource, found},
    search::Search,
};

/// The routes of a kind of resource.
pub(crate) fn routes<R: Resource>() -> Vec<Route> {
    let list = path::resources(R::KIND);
    let one = path::resource(R::KIND, "{id}");
    let mut routes = vec![
        Route::unlisted(Method::GET, list, needs(R::NEEDS, search::<R>)),
        Route::unlisted(Method::GET, one, needs(R::NEEDS, read::<R>)),
    ];
    routes.extend(R::others().into_iter().map(|(_, route)| route));
    routes
}

/// An answer in FHIR.
pub(crate) fn fhir(resource: &Value) -> Result<Response, Problem> {
    Ok(content("application/fhir+json", json::write(resource)?))
}

/// Refuses unless the token lets a program do this with a kind of resource. What the person may who uses
/// the program has been looked at before.
pub(crate) fn permits(
    caller: &mut Caller,
    kind: &str,
    interaction: Interaction,
    called: &str,
) -> Result<(), Problem> {
    if granted(&caller.principal().scopes, kind, interaction).is_some() {
        return Ok(());
    }
    let why = json!({ "reason": "scope", "type": kind, "interaction": called });
    let detail = format!("This token holds no scope permitting {called} on {kind}.");
    Err(caller.turn_away(why, &detail))
}

async fn search<R: Resource>(
    caller: &mut Caller,
    here: Here,
    RawQuery(query): RawQuery,
) -> Result<Response, Problem> {
    permits(caller, R::KIND, Interaction::Search, "search")?;
    let search = Search::read(R::PARAMETERS, query.as_deref().unwrap_or_default())?;
    let filter = search.filter()?;
    let mut records = Records::new(caller, R::purpose(&search), &here.installation);
    let found = found::<R>(&mut records, filter, R::ORDER, search.paging()).await?;
    let links = search.links(&format!("{}/{}", here.base, R::KIND), found.total);
    fhir(&searchset(
        &here.base,
        found.total,
        &links,
        found.resources,
        &found.withheld,
    ))
}

async fn read<R: Resource>(
    caller: &mut Caller,
    here: Here,
    Id(id): Id,
) -> Result<Response, Problem> {
    permits(caller, R::KIND, Interaction::Read, "read")?;
    let mut records = Records::new(caller, None, &here.installation);
    let row = R::one(&mut records, id, R::only()).await;
    let row = row.map_err(|problem| match problem.kind {
        Kind::NotFound => Problem::not_found(format!("No such {}.", R::KIND)),
        _ => problem,
    })?;
    let rows = [row];
    let parts = R::Parts::of(&rows, &mut records).await?;
    let [row] = rows;
    let resource = row.write(&parts).map_err(Problem::not_implemented)?;
    fhir(&resource)
}

/// What nothing else here answers to: every other address, and every other method at one that is there.
///
/// A program that asks for something FHIR has and this server has not is told where to look up what it
/// has.
pub(crate) fn not_served(served: &[Route]) -> Vec<Route> {
    let everything_else = ["/fhir", "/fhir/", "/fhir/{*rest}"];
    let mut addresses: Vec<&str> = served.iter().map(Route::path).collect();
    addresses.extend(everything_else);
    addresses.sort_unstable();
    addresses.dedup();
    let methods = [
        Method::GET,
        Method::POST,
        Method::PUT,
        Method::PATCH,
        Method::DELETE,
        Method::OPTIONS,
    ];
    let mut routes = Vec::new();
    for address in addresses {
        let taken: Vec<_> = served
            .iter()
            .filter(|route| route.path() == address)
            .map(Route::method)
            .collect();
        for method in methods.iter().filter(|method| !taken.contains(method)) {
            routes.push(Route::unlisted(
                method.clone(),
                address,
                signed_in(nothing_here),
            ));
        }
    }
    routes
}

async fn nothing_here(_: &mut Caller, address: Uri) -> Result<Response, Problem> {
    let (here, statement) = (address.path(), path::METADATA);
    Err(Problem::not_found(format!(
        "This server does not serve {here}. See {statement} for what it does serve."
    )))
}
