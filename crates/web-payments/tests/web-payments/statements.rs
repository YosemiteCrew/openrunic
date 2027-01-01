//! The list of balances: by age, by words, and what is ticked on it.

use openrunic_api_patients::path::PATIENTS;
use openrunic_api_payments::path::WORKLIST;
use openrunic_app_core::testing::{Role, Visitor};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::payments::another;
use crate::support::{NOT_DONE, Office, markup, office, office_today, page, stand_in};

const STATEMENTS: &str = "/billing/statements";
const BALANCES: Role = Role::Table;

/// The names in the list, from the top.
fn names(visitor: &Visitor) -> Vec<String> {
    let rows = visitor.find(BALANCES.named("Patient balances")).rows();
    let who = rows.into_iter().map(|mut row| row.remove(1));
    who.map(|who| {
        who.split("OR-")
            .next()
            .unwrap_or_default()
            .trim()
            .to_owned()
    })
    .collect()
}

#[tokio::test]
async fn the_ageing_stands_above_the_balances_it_explains() {
    let visitor = office_today().await.at(STATEMENTS).await;
    visitor.find(Role::Heading.named("Statements and AR"));
    let strip = visitor.find(Role::Region.named("Accounts receivable by age"));
    for says in [
        "0 to 30 days$362.00On track",
        "31 to 60 days$192.50Ageing",
        "61 to 90 days$85.00Chase these",
        "91 days and over$310.00Chase these",
    ] {
        strip.says(says);
    }
    // What the chips say is the same money.
    let chips = visitor.find(Role::Group.named("Ageing bucket"));
    let chips: Vec<_> = chips
        .all(Role::Button)
        .iter()
        .map(|chip| (chip.name(), chip.is_on()))
        .collect();
    assert_eq!(
        chips,
        [
            ("All 11".to_owned(), true),
            ("0 to 30 days $362.00".to_owned(), false),
            ("31 to 60 days $192.50".to_owned(), false),
            ("61 to 90 days $85.00".to_owned(), false),
            ("91 days and over $310.00".to_owned(), false),
        ]
    );
}

/// The newer of two statements asks for what the older one does, and for two services that came in since. Each row says what its
/// statement asks for. Together they come to what is owed.
#[tokio::test]
async fn what_two_statements_ask_for_is_in_the_ageing_once() {
    let office = office_today().await;
    let first = office.statement(3_300).await;
    office.charges_more_since(&first).await;
    let why = "The sums by age count it once, without what was paid after the statement.";
    office.at(STATEMENTS).await.does_not_see(why);
    another(&office, &first, 4_800).await;
    let visitor = office.at(STATEMENTS).await;
    visitor.sees(why);
    let strip = visitor.find(Role::Region.named("Accounts receivable by age"));
    strip.says("0 to 30 days$377.00On track");
    strip.says("31 to 60 days$192.50Ageing");
    visitor.find("0 to 30 days $377.00");
    let rows = visitor.find(BALANCES.named("Patient balances")).rows();
    for balance in ["48.00 US dollars", "33.00 US dollars"] {
        assert!(rows.iter().any(|row| row[2].contains(balance)), "{balance}");
    }
}

#[tokio::test]
async fn balances_in_two_currencies_are_two_amounts() {
    let office = office_today().await;
    office
        .writes_in("EUR", office.statement(3_800).await.id)
        .await;
    let visitor = office.at(STATEMENTS).await;
    let strip = visitor.find(Role::Region.named("Accounts receivable by age"));
    let in_euros = strip.text().matches('€').count();
    assert_eq!(in_euros, 1, "{}", strip.text());
    strip.says("€38.00 + $");
    // What she paid last was in dollars, whatever she owes.
    let rows = visitor.find(BALANCES.named("Patient balances")).rows();
    let hers = rows
        .iter()
        .find(|row| row[2].contains("38.00 euros"))
        .unwrap();
    assert!(hers[5].ends_with("$30.00"), "{hers:?}");
}

#[tokio::test]
async fn every_balance_says_how_old_it_is_and_what_has_happened_to_it() {
    let office = office_today().await;
    let mut visitor = office.at(STATEMENTS).await;
    let page = markup(&mut visitor).await;
    for (tone, age) in [
        ("success", "0 to 30 days"),
        ("neutral", "31 to 60 days"),
        ("danger", "91 days and over"),
    ] {
        let mut badges = page.split("or-badge--").skip(1);
        let is_so = |badge: &str| badge.starts_with(tone) && badge.contains(age);
        let badge = badges.find(|badge| is_so(badge.split("</span>").next().unwrap()));
        assert!(badge.is_some(), "{age}");
    }
    let rows = visitor.find(BALANCES.named("Patient balances")).rows();
    assert_eq!(rows.len(), 11);
    let of = |balance: &str| {
        let row = rows.iter().find(|row| row[2].contains(balance)).unwrap();
        row[1..7].join(" | ").replace("OR-", " OR-")
    };
    let paid = |days| office.day(days).strftime("%-d %b").to_string();
    assert_eq!(
        of("310.00"),
        "Stubbins, Dummonde OR-100866 | 310.00 US dollars | 91 days and over | 3 | None recorded | Final notice"
    );
    assert_eq!(
        of("33.00"),
        format!(
            "Fakeley, Syntheta OR-100702 | 33.00 US dollars | 31 to 60 days | 1 | {} $45.00 | First notice",
            paid(-60)
        )
    );
    assert_eq!(
        of("84.50"),
        format!(
            "Patientsson, Tess OR-100482 | 84.50 US dollars | 31 to 60 days | 1 | {} $30.00 | Statement sent",
            paid(0)
        )
    );
    assert_eq!(
        of("38.00"),
        format!(
            "Patientsson, Tess OR-100482 | 38.00 US dollars | 0 to 30 days | 0 | {} $30.00 | No statement sent",
            paid(0)
        )
    );
}

#[tokio::test]
async fn whoever_owes_the_most_stands_at_the_top() {
    let visitor = office().await.at(STATEMENTS).await;
    assert_eq!(names(&visitor)[0], "Stubbins, Dummonde");
    assert_eq!(names(&visitor)[10], "Notreal, Fictitia");
}

#[tokio::test]
async fn a_chip_shows_one_bucket_and_has_an_address() {
    let mut visitor = office_today().await.at(STATEMENTS).await;
    visitor.press("91 days and over $310.00").await;
    assert_eq!(visitor.address(), "/billing/statements?bucket=91");
    assert_eq!(names(&visitor), ["Stubbins, Dummonde"]);
    // The sums are about everything that is owed all the same.
    visitor
        .find(Role::Region.named("Accounts receivable by age"))
        .says("$362.00");
    visitor.press("All 11").await;
    assert_eq!(names(&visitor).len(), 11);
}

#[tokio::test]
async fn the_palette_goes_to_the_oldest_bucket_and_back() {
    let mut visitor = office_today().await.at(STATEMENTS).await;
    visitor.press("Show balances over 90 days").await;
    assert_eq!(names(&visitor), ["Stubbins, Dummonde"]);
    visitor.press("Show every balance").await;
    assert_eq!(names(&visitor).len(), 11);
}

/// The palette is another way to the buttons of the page, and no way out of a search.
#[tokio::test]
async fn the_palette_keeps_the_words_and_leaves_no_hidden_tick() {
    let mut visitor = office_today().await.at(STATEMENTS).await;
    visitor.fill("Search balances", "patientsson");
    visitor.leave("Search balances").await;
    visitor.press("Show balances over 90 days").await;
    assert_eq!(visitor.find("Search balances").value(), "patientsson");
    visitor.sees("No balances in 91 days and over");
    visitor.press("Show every balance").await;
    assert_eq!(visitor.find("Search balances").value(), "patientsson");
    assert_eq!(names(&visitor), ["Patientsson, Tess", "Patientsson, Tess"]);
    // The words are in the way of an address, so they were sent along.
    assert_eq!(visitor.address(), STATEMENTS);

    visitor.fill("Search balances", "fakel");
    visitor.leave("Search balances").await;
    visitor.tick("Select Fakeley, Syntheta");
    visitor.leave("Select Fakeley, Syntheta").await;
    visitor.press("Show every balance").await;
    assert_eq!(names(&visitor), ["Fakeley, Syntheta"]);
    assert!(visitor.find("Select Fakeley, Syntheta").is_on());
}

/// Every balance hides no tick, so all of them stay. One bucket would hide some, so none of them does, as with a chip.
#[tokio::test]
async fn the_palette_keeps_what_is_ticked_when_it_shows_every_balance() {
    let mut visitor = office_today().await.at(STATEMENTS).await;
    visitor.press("91 days and over $310.00").await;
    visitor.tick("Select Stubbins, Dummonde");
    visitor.leave("Select Stubbins, Dummonde").await;
    visitor.press("Show every balance").await;
    assert_eq!(names(&visitor).len(), 11);
    assert!(visitor.find("Select Stubbins, Dummonde").is_on());
    visitor.sees("1 selected.");
    visitor.press("Show balances over 90 days").await;
    assert_eq!(names(&visitor), ["Stubbins, Dummonde"]);
    visitor.sees("Select accounts to run statements for.");
}

#[tokio::test]
async fn somebody_is_found_by_name_and_by_number_and_neither_stands_in_the_address() {
    let office = office().await;
    let mut visitor = office.at(STATEMENTS).await;
    for (words, found) in [
        ("fakel", vec!["Fakeley, Syntheta"]),
        ("OR-100866", vec!["Stubbins, Dummonde"]),
        (
            "patientsson",
            vec!["Patientsson, Tess", "Patientsson, Tess"],
        ),
    ] {
        visitor.fill("Search balances", words);
        visitor.leave("Search balances").await;
        assert_eq!(names(&visitor), found, "{words}");
        assert_eq!(visitor.address(), STATEMENTS);
        assert_eq!(visitor.find("Search balances").value(), words);
    }
    let log = office.server.log().join("\n").to_lowercase();
    assert!(!log.contains("fakel") && !log.contains("100866"), "{log}");
}

#[tokio::test]
async fn a_bucket_and_words_go_together() {
    let mut visitor = office_today().await.at(STATEMENTS).await;
    visitor.fill("Search balances", "patientsson");
    visitor.press_enter("Search balances").await;
    visitor.press("0 to 30 days $362.00").await;
    assert_eq!(names(&visitor), ["Patientsson, Tess"]);
    visitor.sees("38.00 US dollars");
    assert_eq!(visitor.find("Search balances").value(), "patientsson");
    // The words are in the way of an address, so the chip sent them along.
    assert_eq!(visitor.address(), STATEMENTS);
}

#[tokio::test]
async fn nobody_found_is_said_and_not_shown_as_an_empty_table() {
    let mut visitor = office().await.at(STATEMENTS).await;
    visitor.fill("Search balances", "zzzz");
    visitor.press_enter("Search balances").await;
    visitor.sees("No balances");
    visitor.finds_no(BALANCES.named("Patient balances"));
    visitor.finds_no("Preview statement run");
}

#[tokio::test]
async fn a_tick_is_counted_and_can_be_taken_back() {
    let mut visitor = office().await.at(STATEMENTS).await;
    visitor.sees("Select accounts to run statements for.");
    visitor.tick("Select Fakeley, Syntheta");
    visitor.leave("Select Fakeley, Syntheta").await;
    visitor.sees("1 selected.");
    visitor.tick("Select Stubbins, Dummonde");
    visitor.leave("Select Stubbins, Dummonde").await;
    visitor.sees("2 selected.");
    for name in ["Select Fakeley, Syntheta", "Select Stubbins, Dummonde"] {
        visitor.untick(name);
        visitor.leave(name).await;
    }
    visitor.sees("Select accounts to run statements for.");
}

#[tokio::test]
async fn another_bucket_drops_what_is_ticked_so_that_no_hidden_account_is_in_a_run() {
    let mut visitor = office_today().await.at(STATEMENTS).await;
    visitor.tick("Select Fakeley, Syntheta");
    visitor.leave("Select Fakeley, Syntheta").await;
    visitor.press("91 days and over $310.00").await;
    visitor.sees("Select accounts to run statements for.");
    visitor.press("All 11").await;
    assert!(!visitor.find("Select Fakeley, Syntheta").is_on());
}

#[tokio::test]
async fn what_a_search_has_left_out_is_in_no_run_and_comes_back_with_it() {
    let office = office_today().await;
    let mut visitor = office.at(STATEMENTS).await;
    visitor.tick("Select Fakeley, Syntheta");
    visitor.tick("Select Notreal, Fictitia");
    visitor.leave("Select Notreal, Fictitia").await;
    visitor.sees("2 selected.");
    visitor.fill("Search balances", "notreal");
    visitor.leave("Search balances").await;
    // Nobody sees the other one, so it does not count.
    visitor.sees("1 selected.");
    visitor.press("Preview statement run").await;
    visitor.find(Role::Dialog.named("Statement for Fictitia Notreal"));
    visitor.press("Close").await;
    // Whoever ticks something else meanwhile does not lose it either.
    visitor.untick("Select Notreal, Fictitia");
    visitor.leave("Select Notreal, Fictitia").await;
    visitor.fill("Search balances", "");
    visitor.leave("Search balances").await;
    visitor.sees("1 selected.");
    assert!(visitor.find("Select Fakeley, Syntheta").is_on());
    assert!(!visitor.find("Select Notreal, Fictitia").is_on());
}

#[tokio::test]
async fn what_is_ticked_is_still_ticked_when_the_balances_come_back() {
    let office = office().await;
    let mut visitor = office.at(STATEMENTS).await;
    let there = office.demo.signed_in_as("biller").get(WORKLIST).await;
    let there: Value = serde_json::from_str(&there.text()).unwrap();
    visitor.tick("Select Fakeley, Syntheta");
    office.api.is_silent("GET", WORKLIST);
    visitor.press("Select every account in this view").await;
    visitor.finds_no("Select Fakeley, Syntheta");
    office.api.answers("GET", WORKLIST, &there);
    visitor.press(Role::Button.named("Try again")).await;
    visitor.sees("1 selected.");
    assert!(visitor.find("Select Fakeley, Syntheta").is_on());
}

#[tokio::test]
async fn whoever_ticks_everything_is_told_when_nothing_became_of_it() {
    let office = office().await;
    let mut visitor = office.at(STATEMENTS).await;
    visitor.tick("Select Fakeley, Syntheta");
    office.api.says_once("GET", WORKLIST, 503, &json!({}));
    visitor.press("Select every account in this view").await;
    assert_eq!(visitor.status(), 422);
    visitor.sees(NOT_DONE);
    visitor.sees("1 selected.");
}

/// Until when a balance is on hold is in no address, and neither is why. So whichever of them was typed is sent once
/// more with everything else.
#[tokio::test]
async fn what_is_typed_into_a_question_is_still_there_when_the_balances_come_back() {
    let office = office().await;
    let there = office.demo.signed_in_as("biller").get(WORKLIST).await;
    let there: Value = serde_json::from_str(&there.text()).unwrap();
    let statement = office.statement(3_800).await.id;
    for (field, typed) in [("Until", "2027-01-31"), ("Why it is on hold", "Waiting")] {
        let mut visitor = office.at(STATEMENTS).await;
        visitor
            .open(&format!("{STATEMENTS}?statement={statement}&step=ask-hold"))
            .await;
        visitor.fill(field, typed);
        office.api.is_silent("GET", WORKLIST);
        // The other one is missing, so nothing is put on hold.
        visitor.press("Put on hold").await;
        assert_eq!(visitor.status(), 422, "{field}");
        office.api.answers("GET", WORKLIST, &there);
        visitor.press(Role::Button.named("Try again")).await;
        assert_eq!(visitor.find(field).value(), typed);
    }
}

#[tokio::test]
async fn everything_that_is_listed_can_be_ticked_at_once_and_nothing_else() {
    let office = office_today().await;
    let mut visitor = office.at("/billing/statements?bucket=61-90").await;
    visitor.press("Select every account in this view").await;
    visitor.sees("2 selected.");
    assert!(visitor.find("Select Nullsson, Placeholder").is_on());
    assert!(visitor.find("Select Mockford, Sampleton").is_on());
}

#[tokio::test]
async fn nothing_is_owed_says_so() {
    let (_, _, mut visitor) = stand_in().await;
    visitor.open(STATEMENTS).await;
    visitor.sees("Patient balances, how old they are, and how to collect them.");
    visitor.sees("No balances Nothing is outstanding in this view. A balance appears here once a statement has been made");
    let on = visitor.find(Role::Link.named("Go to remittance"));
    assert_eq!(on.attribute("href"), Some("/billing/remittance"));
    visitor.open("/billing/statements?bucket=61-90").await;
    visitor.sees("No balances in 61 to 90 days");
}

#[tokio::test]
async fn balances_that_did_not_come_are_not_an_empty_list() {
    let (api, _, mut visitor) = stand_in().await;
    api.is_silent("GET", WORKLIST);
    visitor.open("/billing/statements?bucket=91").await;
    visitor.does_not_see("No balances");
    let again = visitor.find(Role::Link.named("Try again"));
    assert_eq!(
        again.attribute("href"),
        Some("/billing/statements?bucket=91")
    );
    visitor.find(Role::Option.named("Show every balance"));
    // Words are in no address, so they are sent once more.
    visitor.fill("Search balances", "fakeley");
    visitor.press_enter("Search balances").await;
    // The palette has no way on that would lose them.
    visitor.finds_no(Role::Option.named("Show every balance"));
    visitor.finds_no(Role::Option.named("Show balances over 90 days"));
    visitor.press(Role::Button.named("Try again")).await;
    assert_eq!(visitor.find("Search balances").value(), "fakeley");
}

/// A balance in the words of the API. The number makes it different from the others.
fn balance(number: u32) -> Value {
    json!({
        "statementId": Uuid::from_u128(1_000 + u128::from(number)),
        "patientId": Uuid::from_u128(u128::from(number)),
        "status": "SENT", "balanceCents": 100_000 - number, "currency": "USD",
        "daysOverdue": 45, "bucket": "31-60", "noticesSent": 1, "lastNoticeAt": null,
        "action": "notice", "actionableAt": null, "lastPaymentAt": null, "lastPaymentCents": null,
    })
}

#[tokio::test]
async fn more_than_a_hundred_balances_have_several_pages() {
    let (api, _, mut visitor) = stand_in().await;
    let balances: Vec<_> = (1..=230).map(balance).collect();
    api.answers("GET", WORKLIST, &json!({ "items": balances, "total": 230 }));
    visitor.open(STATEMENTS).await;
    let rows = |visitor: &Visitor| {
        visitor
            .find(BALANCES.named("Patient balances"))
            .rows()
            .len()
    };
    assert_eq!(rows(&visitor), 100);
    visitor.sees("100 of 230 balances");
    visitor.finds_no("Previous page");
    visitor.press("Next page").await;
    assert_eq!(visitor.address(), "/billing/statements?page=2");
    assert_eq!(rows(&visitor), 100);
    visitor.press("Next page").await;
    assert_eq!(visitor.address(), "/billing/statements?page=3");
    assert_eq!(rows(&visitor), 30);
    visitor.finds_no("Next page");
    visitor.press("Previous page").await;
    assert_eq!(rows(&visitor), 100);
    // An address from yesterday can ask for a page that is not there any more.
    visitor.open("/billing/statements?page=9").await;
    assert_eq!(rows(&visitor), 30);
    // The names of a page are asked for, and not those of all pages.
    let names = api
        .asked()
        .iter()
        .filter(|asked| asked.address.starts_with(PATIENTS))
        .count();
    assert_eq!(names, 5);
}

#[tokio::test]
async fn the_pages_keep_what_is_ticked() {
    let (api, _, mut visitor) = stand_in().await;
    let balances: Vec<_> = (1..=130).map(balance).collect();
    api.answers("GET", WORKLIST, &json!({ "items": balances, "total": 130 }));
    visitor.open(STATEMENTS).await;
    let highest = || {
        let named = Role::Checkbox.named("Select Name not available to you");
        named.within(Role::Row, "999.99 US dollars")
    };
    visitor.tick(highest());
    visitor.leave(highest()).await;
    visitor.sees("1 selected.");
    visitor.press("Next page").await;
    visitor.sees("30 of 130 balances");
    // It is not in a run from here, because nobody sees it.
    visitor.sees("Select accounts to run statements for.");
    visitor.press("Previous page").await;
    visitor.sees("1 selected.");
    assert!(visitor.find(highest()).is_on());
}

/// An office where so many people owe something, and where every one of them is found by whatever somebody types.
async fn crowded(office: &Office, count: u32) {
    let somebody = office.demo.signed_in_as("biller").get(PATIENTS).await;
    let somebody: Value = serde_json::from_str(&somebody.text()).unwrap();
    let person = |number: u32| {
        let mut person = somebody["data"][0].clone();
        person["id"] = json!(Uuid::from_u128(number.into()));
        person
    };
    let balances: Vec<_> = (1..=count).map(balance).collect();
    let people: Vec<_> = (1..=count).map(person).collect();
    let balances = json!({ "items": balances, "total": count });
    office.api.answers("GET", WORKLIST, &balances);
    office.api.answers("GET", PATIENTS, &page(&people));
}

#[tokio::test]
async fn the_pages_of_a_search_keep_its_words() {
    let office = office().await;
    crowded(&office, 130).await;
    let mut visitor = office.at(STATEMENTS).await;
    visitor.fill("Search balances", "ex");
    visitor.press_enter("Search balances").await;
    visitor.sees("100 of 130 balances");
    visitor.press("Next page").await;
    visitor.sees("30 of 130 balances");
    assert_eq!(visitor.find("Search balances").value(), "ex");
    // The words went to the API, for a hundred people at once at most, and into no address of ours.
    assert_eq!(visitor.address(), STATEMENTS);
    let asked = office.api.asked();
    let searches = asked.iter().map(|asked| asked.address.as_str());
    let searches: Vec<_> = searches.filter(|asked| asked.contains("q=ex")).collect();
    assert_eq!(searches.len(), 4);
    for search in searches {
        assert!(
            search.contains("ids=") && search.contains("pageSize=100"),
            "{search}"
        );
    }
}
