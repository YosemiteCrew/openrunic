//! Starting the whole thing.

use std::collections::BTreeSet;

use openrunic_api::testing;
use serde_json::Value;

#[tokio::test]
async fn the_api_starts_on_a_practice_of_its_own() {
    let api = testing::start().await.unwrap();
    let desk = api.signed_in_as("front-desk");
    assert_eq!(desk.get("/bff/v0/patients").await.status, 200);
}

#[tokio::test]
async fn a_test_with_wrong_settings_hears_which_one_it_is() {
    let settings = |name: &str| (name == "PORT").then(|| "many".to_owned());
    let failed = testing::start_with(&settings).await.err().unwrap();
    assert!(failed.to_string().contains("PORT"), "{failed}");
}

#[tokio::test]
async fn it_starts_in_the_middle_of_a_clinic_day_when_somebody_wants_one() {
    let api = testing::start_on("2026-08-12".parse().unwrap(), &|_| None)
        .await
        .unwrap();
    let desk = api.signed_in_as("front-desk");
    let day = "/bff/v0/appointments?from=2026-08-12T00:00:00Z&to=2026-08-13T00:00:00Z&pageSize=100";
    let bookings: Value = desk.get(day).await.json().unwrap();
    let bookings = bookings["data"].as_array().unwrap().iter();
    let how_far: BTreeSet<_> = bookings
        .map(|booking| booking["status"].as_str().unwrap())
        .collect();
    assert!(
        how_far.is_superset(&["BOOKED", "CHECKED_IN", "ROOMED"].into()),
        "{how_far:?}"
    );
}
