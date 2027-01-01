//! What nobody expects is refused or done, and never breaks anything. Whoever gets a 500 for what they have typed calls
//! the practice's own support, and somebody looks for a mistake that is not there.

use openrunic_api::testing;
use openrunic_api_fhir::path;
use serde_json::{Value, json};
use tokio::join;

use crate::{
    asks::{Ask, Chart},
    support::{OKAFOR, everything},
};

/// What a field gets that is about something else: of every kind that JSON has, and at the edges of what a computer
/// can count, write down or call a day.
fn odd_values() -> [Value; 12] {
    [
        json!(null),
        json!([null]),
        json!({ "a": { "b": [1] } }),
        json!(" \u{feff}\u{202e}"),
        json!("a\0b"),
        json!("w".repeat(100_000)),
        json!(u64::MAX),
        json!(i32::MAX),
        json!(-0.5),
        json!("0001-01-01"),
        json!("9999-12-31T23:59:59.999Z"),
        json!("00000000-0000-0000-0000-000000000000"),
    ]
}

/// The same for what stands in an address.
const ODD_WORDS: [&str; 10] = [
    "",
    "%00",
    "%FF",
    "%F0%9F%A7%AA",
    "99999999999999999999",
    "-1",
    "'%20OR%201=1%20--",
    "0001-01-01",
    "9999-12-31T23:59:59.999Z",
    "a|b|c,d,",
];

/// Whether something broke. A route that needs a partner says that there is none, and that is no accident.
fn broke(status: u16) -> bool {
    status >= 500 && status != 501
}

#[tokio::test]
async fn no_field_of_a_body_can_break_a_route() {
    let api = testing::start().await.unwrap();
    let chart = Chart::new(&api, everything(&api, api.practice, OKAFOR).await).await;
    let mut wrong = Vec::new();
    for ask in chart.asks() {
        let person = api.signed_in(chart.whoever_may(&ask).clone());
        let fields = ask.body.as_ref().and_then(Value::as_object);
        for field in fields.into_iter().flatten().map(|(field, _)| field) {
            for value in odd_values() {
                let mut odd = ask.clone();
                odd.body.as_mut().unwrap()[field] = value;
                let answer = odd.of(&person).await;
                if broke(answer.status) {
                    wrong.push(format!("{odd:.300?} is answered with {answer}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[tokio::test]
async fn no_parameter_of_an_address_can_break_a_route() {
    let api = testing::start().await.unwrap();
    let chart = Chart::new(&api, everything(&api, api.practice, OKAFOR).await).await;
    let mut asks: Vec<(Ask, Vec<String>)> = Vec::new();
    for ask in chart.asks() {
        let names = chart.parameters(&ask);
        asks.push((ask, names));
    }
    // Other programs are told of theirs in the statement about the server.
    let doctor = api.signed_in(chart.doctor.clone());
    let statement: Value = doctor.get("/fhir/metadata").await.json().unwrap();
    for kind in statement["rest"][0]["resource"].as_array().unwrap() {
        let names = kind["searchParam"].as_array().into_iter().flatten();
        let names = names.map(|parameter| parameter["name"].as_str().unwrap().to_owned());
        let route = path::resources(kind["type"].as_str().unwrap());
        let ask = Ask {
            method: "GET".to_owned(),
            path: route.clone(),
            route,
            body: None,
        };
        asks.push((ask, names.collect()));
    }
    let (mut wrong, mut count) = (Vec::new(), 0);
    for (ask, names) in asks {
        let person = api.signed_in(chart.whoever_may(&ask).clone());
        for name in names {
            for word in ODD_WORDS {
                let odd = ask.with(&name, word);
                let answer = odd.of(&person).await;
                count += 1;
                if broke(answer.status) {
                    wrong.push(format!(
                        "{} {} is answered with {answer}",
                        odd.method, odd.path
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(count > 3_000, "{count}");
}

/// Somebody clicks twice, or two people do the same thing at the same moment.
#[tokio::test]
async fn nothing_breaks_when_it_is_done_twice_at_the_same_moment() {
    let api = testing::start().await.unwrap();
    let chart = Chart::new(&api, everything(&api, api.practice, OKAFOR).await).await;
    let mut wrong = Vec::new();
    for ask in chart.asks() {
        let person = api.signed_in(chart.whoever_may(&ask).clone());
        let (first, second) = join!(ask.of(&person), ask.of(&person));
        if broke(first.status) || broke(second.status) {
            wrong.push(format!(
                "{ask:?} is answered with {first} and with {second}"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
