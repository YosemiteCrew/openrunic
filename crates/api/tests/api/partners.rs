//! Prescriptions and visits by video: with the demo vendors for whoever works on the software, and without
//! anybody in a practice that has not chosen a vendor yet.

use openrunic_api::testing;
use serde_json::{Value, json};
use url::Url;

use crate::{
    asks::Chart,
    support::{OKAFOR, everything},
};

#[tokio::test]
async fn the_demo_vendors_carry_a_prescription_and_open_a_room() {
    let api = testing::start().await.unwrap();
    let chart = Chart::new(&api, everything(&api, api.practice, OKAFOR).await).await;
    let doctor = api.signed_in(chart.doctor.clone());

    let prescription = format!(
        "/bff/v0/medications/prescriptions/{}",
        chart.rows["/medications/prescriptions"]
    );
    assert_eq!(
        doctor
            .post(&format!("{prescription}/sign"), &json!({}))
            .await
            .status,
        200
    );
    let sent = doctor
        .post(&format!("{prescription}/transmit"), &json!({}))
        .await;
    assert_eq!(sent.status, 200, "{sent}");

    let visit = format!("/bff/v0/telehealth/{}/join", chart.rows["/telehealth"]);
    let joined = doctor
        .post(
            &visit,
            &json!({ "role": "host", "participantId": chart.doctor.subject }),
        )
        .await;
    assert_eq!(joined.status, 200, "{joined}");
    let joined: Value = joined.json().unwrap();
    // A name that ends in this leads nowhere, so nobody who gets hold of the link ends up with a stranger.
    let link = Url::parse(joined["joinUrl"].as_str().unwrap()).unwrap();
    assert!(link.host_str().unwrap().ends_with(".invalid"));
}

#[tokio::test]
async fn the_demo_network_takes_no_controlled_substance() {
    let api = testing::start().await.unwrap();
    let chart = Chart::new(&api, everything(&api, api.practice, OKAFOR).await).await;
    let doctor = api.signed_in(chart.doctor.clone());
    let asks = chart.asks();
    let another = asks
        .iter()
        .find(|ask| ask.name() == "POST /medications/prescriptions")
        .unwrap();
    let mut body = another.body.clone().unwrap();
    body["controlledSchedule"] = json!("2");
    let written: Value = doctor.post(&another.path, &body).await.json().unwrap();
    let prescription = format!("{}/{}", another.path, written["id"].as_str().unwrap());
    assert_eq!(
        doctor
            .post(&format!("{prescription}/sign"), &json!({}))
            .await
            .status,
        200
    );
    let sent = doctor
        .post(&format!("{prescription}/transmit"), &json!({}))
        .await;
    assert_eq!(sent.status, 409, "{sent}");
}

#[tokio::test]
async fn a_practice_without_a_vendor_is_told_so() {
    let production = |name: &str| match name {
        "OPENRUNIC_ENV" => Some("production".to_owned()),
        "OPENRUNIC_AUTH_MODE" => Some("demo-tokens".to_owned()),
        _ => None,
    };
    let api = testing::start_with(&production).await.unwrap();
    let chart = Chart::new(&api, everything(&api, api.practice, OKAFOR).await).await;
    let doctor = api.signed_in(chart.doctor.clone());
    assert!(!chart.rows.contains_key("/telehealth"));
    let visit = format!(
        "/bff/v0/appointments/{}/telehealth",
        chart.rows["/appointments"]
    );
    let opened = doctor.post(&visit, &json!({})).await;
    assert_eq!(opened.status, 501, "{opened}");

    let prescription = format!(
        "/bff/v0/medications/prescriptions/{}",
        chart.rows["/medications/prescriptions"]
    );
    assert_eq!(
        doctor
            .post(&format!("{prescription}/sign"), &json!({}))
            .await
            .status,
        200
    );
    let sent = doctor
        .post(&format!("{prescription}/transmit"), &json!({}))
        .await;
    assert_eq!(sent.status, 501, "{sent}");
}
