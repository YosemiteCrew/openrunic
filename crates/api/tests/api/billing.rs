//! What is done on the fee sheet, and what the statement says then. The routes of the two are in different crates.

use openrunic_api::testing;
use openrunic_api_core::testing::Person;
use openrunic_database::{Filter, tables::financial::Statement};
use openrunic_schema::Instant;
use serde_json::{Value, json};

const CHARGES: &str = "/bff/v0/charges";
const PAYMENTS: &str = "/bff/v0/payments";

async fn read(biller: &Person<'_>, address: &str) -> Value {
    let answer = biller.get(address).await;
    assert_eq!(answer.status, 200, "{address}: {answer}");
    answer.json().unwrap()
}

async fn done(biller: &Person<'_>, address: &str, body: Value) -> Value {
    let answer = biller.post(address, &body).await;
    assert!([200, 201].contains(&answer.status), "{address}: {answer}");
    answer.json().unwrap()
}

/// Where something is, as an app finds it.
fn at(list: &str, id: &Value) -> String {
    format!("{list}/{}", id.as_str().unwrap())
}

/// Pays so much for a charge, and says where the payment is.
async fn pays(biller: &Person<'_>, charge: &Value, cents: i32) -> String {
    let part = json!({
        "patientId": charge["patientId"], "chargeItemId": charge["id"], "amountCents": cents,
    });
    let payment = json!({
        "patientId": charge["patientId"], "source": "PATIENT", "method": "CASH",
        "status": "POSTED", "amountCents": cents, "allocations": [part], "settles": true,
    });
    at(PAYMENTS, &done(biller, PAYMENTS, payment).await["id"])
}

/// What a statement about one visit asks for, and what is open on that visit altogether.
async fn figures(biller: &Person<'_>, statement: &str) -> (i64, i64) {
    let says = read(biller, statement).await["balanceCents"].clone();
    let lines = read(biller, &format!("{statement}/lines")).await;
    let [line] = lines["data"].as_array().unwrap().as_slice() else {
        panic!("{lines}");
    };
    // It says the same beside the visit.
    assert_eq!(line["askedForCents"], says, "{line}");
    let open = line["outstandingCents"].as_i64().unwrap();
    (says.as_i64().unwrap(), open)
}

/// A service is removed by mistake and restored. The same service was given once more, and that one was entered after the
/// statement had gone out. Somebody pays and gets money back all the while. The statement asks for the first one as before,
/// and never for the second one.
#[tokio::test]
async fn a_statement_knows_a_restored_service_from_another_one_like_it() {
    let api = testing::start_on(Instant::now().day(), &|_| None);
    let api = api.await.unwrap();
    let biller = &api.signed_in_as("biller");
    let filter = Filter::default().is("balanceCents", 7_500);
    let statement = api.rows::<Statement>(&filter).await.unwrap().remove(0).id;
    let statement = &format!("/bff/v0/statements/{statement}");
    // Another balance and the old one again, so that it is kept what it asks for.
    for balance in [7_600, 7_500] {
        let change = json!({ "balanceCents": balance });
        assert_eq!(biller.patch(statement, &change).await.status, 200);
    }
    assert_eq!(figures(biller, statement).await, (7_500, 7_500));
    let open = read(biller, &format!("{statement}/lines")).await["data"][0]["open"].clone();
    let [other, first] = [0, 1].map(|place| at(CHARGES, &open[place]["chargeItemId"]));
    let other_charge = read(biller, &other).await;
    let charge = read(biller, &first).await;

    // The same once more, on the same visit and day and by the same person.
    let mut same = charge.clone();
    let of_its_own = ["id", "status", "createdAt", "updatedAt"];
    let fields = same.as_object_mut().unwrap();
    fields.retain(|name, value| !of_its_own.contains(&name.as_str()) && !value.is_null());
    let second = done(biller, CHARGES, same).await;
    let reason = json!({ "voidReason": "Entered twice." });
    done(biller, &format!("{first}/void"), reason).await;
    let for_the_other = pays(biller, &other_charge, 300).await;
    assert_eq!(figures(biller, statement).await, (5_000, 7_200));
    let for_the_second = pays(biller, &second, 700).await;
    assert_eq!(figures(biller, statement).await, (5_000, 6_500));

    let restored = done(biller, &format!("{first}/restore"), json!({})).await;
    assert_eq!(restored["id"], charge["id"]);
    let for_the_first = pays(biller, &restored, 200).await;
    assert_eq!(figures(biller, statement).await, (7_000, 8_500));
    for (step, says) in [
        (format!("{for_the_second}/refund"), (7_000, 9_200)),
        (format!("{for_the_first}/void"), (7_200, 9_400)),
        (format!("{for_the_other}/refund"), (7_500, 9_700)),
    ] {
        done(biller, &step, json!({ "settles": true })).await;
        assert_eq!(figures(biller, statement).await, says, "{step}");
    }
}
