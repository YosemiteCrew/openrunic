//! Whether somebody is registered already, as the form says it.

use axum::http::Request;
use openrunic_api_patients::path::PATIENTS;
use openrunic_app_core::testing::{Role, Visitor};
use serde_json::{Value, json};

use crate::support::{desk, patient, practice_has, stand_in};

const REGISTER: &str = "Register patient";
const HELD: &str = "Registration is held until the possible duplicate above is resolved.";

/// One telephone for a whole household.
const HOUSEHOLD: &str = "+1 555 0142 118";

/// Who is in the practice already.
fn known() -> Vec<Value> {
    let known = |mrn, given, family, born: &str, phone: &str| {
        patient(
            mrn,
            given,
            family,
            json!({ "birthDate": born, "telecom": { "phoneMobile": phone } }),
        )
    };
    let mut preferred = known(
        "OR-100005",
        "Testina",
        "Patientsson",
        "1991-06-30",
        "+1 555 0142 900",
    );
    preferred["name"]["preferred"] = json!("Tess");
    vec![
        known("OR-100001", "Dana", "Patientsson", "1987-03-14", HOUSEHOLD),
        known("OR-100002", "Ari", "Patientsson", "2018-09-02", HOUSEHOLD),
        known("OR-100003", "Mia", "Patientsson", "2018-09-02", HOUSEHOLD),
        known(
            "OR-100004",
            "Exampla",
            "Nullsson",
            "1974-02-11",
            "+1 555 0142 204",
        ),
        preferred,
        known(
            "OR-100006",
            "Ingrid",
            "Patientsson",
            "1966-04-21",
            "+49 30 5550142777",
        ),
        // The accent is part of the letter here. A keyboard can also make it a sign of its own.
        known("OR-100007", "Jos\u{e9}", "Fakeley", "1980-12-05", ""),
    ]
}

/// What the page shows about duplicates: whether it holds the registration, and the number and the reasons of each.
struct Shown {
    is_held: bool,
    matches: Vec<(String, Vec<String>)>,
}

/// Fills in the form while these people are in the practice.
async fn registers(
    known: &[Value],
    given: &str,
    family: &str,
    born: &str,
    phone: &str,
) -> (Shown, Visitor) {
    let (api, _, mut visitor) = stand_in().await;
    practice_has(&api, known, known.len());
    let shown = fills_in(&mut visitor, given, family, born, phone).await;
    (shown, visitor)
}

/// Fills in the form, and gives what the page says about it.
async fn fills_in(
    visitor: &mut Visitor,
    given: &str,
    family: &str,
    born: &str,
    phone: &str,
) -> Shown {
    visitor.open("/patients/new").await;
    visitor.fill("Given name", given);
    visitor.fill("Family name", family);
    visitor.fill("Date of birth", born);
    visitor.fill(
        "Mobile number",
        if phone.is_empty() {
            "+1 555 0100 100"
        } else {
            phone
        },
    );
    // The question would cover the page, so this looks at what the page says while somebody types.
    visitor.leave("Mobile number").await;
    let items = visitor.all(Role::ListItem);
    let matches = items.iter().map(|item| {
        let text = item.text();
        let number = text
            .split_whitespace()
            .find(|word| word.starts_with("OR-"))
            .unwrap_or_default();
        let reasons = REASONS.iter().filter(|reason| text.contains(**reason));
        (
            number.to_owned(),
            reasons.map(|reason| (*reason).to_owned()).collect(),
        )
    });
    let matches = matches.collect();
    let is_held = visitor.text().contains(HELD);
    Shown { is_held, matches }
}

const REASONS: [&str; 6] = [
    "Family name one letter apart",
    "Given name one letter apart",
    "Same family name",
    "Same mobile number",
    "Same given name",
    "Same date of birth",
];

#[derive(Debug, PartialEq)]
enum Says {
    Nothing,
    Similar,
    Held,
}

#[tokio::test]
async fn a_registration_is_held_when_the_name_agrees_and_not_for_a_shared_telephone() {
    let family = "Same family name";
    let phone = "Same mobile number";
    let given = "Same given name";
    let born = "Same date of birth";
    let almost_family = "Family name one letter apart";
    let almost_given = "Given name one letter apart";
    type Row<'a> = (&'a str, [&'a str; 4], Says, &'a str, &'a [&'a str]);
    let rows: [Row; 17] = [
        (
            "a second child on the number of the first",
            ["Sam", "Patientsson", "2021-05-02", HOUSEHOLD],
            Says::Similar,
            "",
            &[family, phone],
        ),
        (
            "twins",
            ["Ava", "Patientsson", "2018-09-02", HOUSEHOLD],
            Says::Similar,
            "",
            &[family, phone, born],
        ),
        (
            "a name heard and not read",
            ["Exampl", "Nullssen", "1974-02-11", ""],
            Says::Similar,
            "OR-100004",
            &[almost_family, almost_given, born],
        ),
        (
            "two letters that have changed places",
            ["Exampla", "Nullssno", "1974-02-11", ""],
            Says::Similar,
            "OR-100004",
            &[almost_family, given, born],
        ),
        (
            "the same person once more",
            ["Exampla", "Nullsson", "1974-02-11", "+1 555 0142 204"],
            Says::Held,
            "OR-100004",
            &[family, phone, given, born],
        ),
        (
            "the same person with one letter wrong",
            ["Exampli", "Nullsson", "1974-02-11", "555 0142 204"],
            Says::Held,
            "OR-100004",
            &[almost_given, family, phone, born],
        ),
        (
            "the name somebody is called by",
            ["Tess", "Patientsson", "1991-06-30", ""],
            Says::Held,
            "OR-100005",
            &[family, given, born],
        ),
        (
            "capitals and small letters",
            ["EXAMPLA", "nullsson", "1974-02-11", "+1 555 0142 204"],
            Says::Held,
            "OR-100004",
            &[family, phone, given, born],
        ),
        (
            "an accent as a sign of its own",
            ["Jose\u{301}", "Fakeley", "1980-12-05", ""],
            Says::Held,
            "OR-100007",
            &[family, given, born],
        ),
        (
            "two people of the same family name",
            ["Xanthippa", "Nullsson", "1991-08-03", "+1 555 0199 777"],
            Says::Nothing,
            "",
            &[],
        ),
        (
            "the end of a number",
            ["Rowan", "Patientsson", "1955-01-01", "0142118"],
            Says::Nothing,
            "",
            &[],
        ),
        (
            "the end of a number of another country",
            ["Rowan", "Patientsson", "1955-01-01", "5550142777"],
            Says::Nothing,
            "",
            &[],
        ),
        (
            "a number that differs in its last digit",
            ["Rowan", "Patientsson", "1955-01-01", "+1 555 0142 119"],
            Says::Nothing,
            "",
            &[],
        ),
        (
            "the number without the code of the country",
            ["Sam", "Patientsson", "2021-05-02", "5550142118"],
            Says::Similar,
            "",
            &[family, phone],
        ),
        (
            "somebody new on a number the practice knows",
            ["Verifia", "Assertson", "1991-02-17", "+1 555 0142 900"],
            Says::Nothing,
            "",
            &[],
        ),
        (
            "only the telephone",
            ["Rowan", "Mockford", "1955-01-01", HOUSEHOLD],
            Says::Nothing,
            "",
            &[],
        ),
        (
            "everything but the names",
            ["", "Somebodyelse", "2018-09-02", HOUSEHOLD],
            Says::Similar,
            "OR-100002",
            &[phone, born],
        ),
    ];
    for (what, [given, family, born, phone], says, number, reasons) in rows {
        let (shown, visitor) = registers(&known(), given, family, born, phone).await;
        let seen = match (shown.is_held, shown.matches.is_empty()) {
            (true, _) => Says::Held,
            (false, true) => Says::Nothing,
            (false, false) => Says::Similar,
        };
        assert_eq!(seen, says, "{what}: {}", visitor.text());
        if let Some((first, why)) = shown.matches.first() {
            assert_eq!(why, reasons, "{what}");
            assert!(number.is_empty() || number == first, "{what}: {first}");
        }
    }
}

#[tokio::test]
async fn one_slip_of_the_finger_is_similar_and_two_are_not() {
    let similar = [
        ("smith", "smyth"),
        ("jon", "john"),
        ("smith", "smtih"),
        ("ab", "ba"),
        ("abcd", "abdc"),
        ("a", "b"),
        ("aa", "a"),
        ("aba", "aa"),
        ("oconnor", "o'connor"),
        ("Müller", "MULLER"),
    ];
    let different = [
        ("smith", "smyhh"),
        ("abc", "cba"),
        ("smith", "smithers"),
        ("kate", "katrina"),
        ("anna", "hannah"),
        ("abcd", "badc"),
        ("abcde", "abdec"),
        ("abab", "baba"),
    ];
    let same = [("smith", "smith"), ("SMITH", " smith ")];
    let rows = similar
        .iter()
        .map(|pair| (pair, "Given name one letter apart"));
    let rows = rows.chain(different.iter().map(|pair| (pair, "")));
    let rows = rows.chain(same.iter().map(|pair| (pair, "Same given name")));
    for (&(one, other), says) in rows {
        // A walk from both ends has to come to the same answer whichever name was typed.
        for (typed, there) in [(one, other), (other, one)] {
            let known = [patient(
                "OR-1",
                there,
                "Wexample",
                json!({ "birthDate": "1990-01-02" }),
            )];
            let (shown, _) = registers(&known, typed, "Somebodyelse", "1990-01-02", "").await;
            let mut expected = vec![says, "Same date of birth"];
            expected.retain(|reason| !reason.is_empty());
            assert_eq!(
                shown.matches,
                [(
                    "OR-1".to_owned(),
                    expected.iter().map(|s| (*s).to_owned()).collect()
                )]
            );
        }
    }
}

#[tokio::test]
async fn a_name_speaks_once_and_a_number_only_when_all_of_it_is_there() {
    // Called Tess on some papers and Tessa on others: the one that is the same counts, and the other adds nothing.
    let tessa = patient(
        "OR-1",
        "Tessa",
        "Wexample",
        json!({ "name": { "preferred": "Tess" }, "telecom": { "phoneMobile": "555 0142" } }),
    );
    let known = [tessa];
    let (shown, _) = registers(&known, "Tess", "Testersen", "1990-01-02", "555 0142").await;
    assert_eq!(
        shown.matches,
        [("OR-1".to_owned(), vec!["Same given name".to_owned()])]
    );
}

#[tokio::test]
async fn an_empty_name_is_like_nobody_s() {
    let known = [patient(
        "OR-1",
        "A",
        "B",
        json!({ "birthDate": "1990-01-02" }),
    )];
    let (shown, _) = registers(&known, "", "Somebodyelse", "1990-01-02", "").await;
    assert_eq!(
        shown.matches,
        [("OR-1".to_owned(), vec!["Same date of birth".to_owned()])]
    );
}

#[tokio::test]
async fn three_are_shown_the_most_likely_first_and_then_by_family_name() {
    let like =
        |mrn, given, family| patient(mrn, given, family, json!({ "birthDate": "1988-04-09" }));
    let known = [
        like("OR-1", "Zeta", "Zima"),
        like("OR-2", "Adia", "abara"),
        like("OR-3", "Mona", "Zimt"),
        like("OR-4", "Kai", "Yest"),
        like("OR-5", "Boba", "Berg"),
    ];
    let (shown, _) = registers(&known, "Kai", "Mockstrom", "1988-04-09", "").await;
    let order: Vec<_> = shown
        .matches
        .iter()
        .map(|(number, _)| number.as_str())
        .collect();
    assert_eq!(order, ["OR-4", "OR-2", "OR-5"]);
}

#[tokio::test]
async fn a_certain_duplicate_holds_the_registration_until_somebody_has_looked() {
    let desk = desk().await;
    let known = desk
        .has(
            json!({ "mrn": "OR-100001", "givenName": "Testina", "familyName": "Wexampleson",
            "preferredName": "Tess", "phoneMobile": HOUSEHOLD }),
        )
        .await;
    let mut visitor = desk.at("/patients/new").await;
    visitor.fill("Given name", "Testina");
    visitor.fill("Family name", "Wexampleson");
    visitor.fill("Date of birth", "1980-02-03");
    visitor.fill("Mobile number", HOUSEHOLD);
    visitor.press(REGISTER).await;
    assert_eq!(visitor.status(), 422);
    visitor.finds_no(Role::AlertDialog);
    visitor.find(Role::Heading.named("This patient may already have a record"));
    visitor
        .find(Role::Alert)
        .says("Registering a second record splits the history for this person.");
    visitor.find(Role::Status).says(HELD);
    visitor.sees("Wexampleson, Tess");
    visitor.sees("OR-100001 · 3 Feb 1980 · 46 y");
    let open = visitor.find(Role::Link.named("Open the existing record for Tess Wexampleson"));
    assert_eq!(
        open.attribute("href"),
        Some(&*format!("/patients/{}", known.id))
    );

    // It is held for the button in the question as well: a page that somebody has kept open does not know yet that the
    // other record is there.
    let kept_open = "mrn=OR-775500&givenName=Testina&familyName=Wexampleson&birthDate=1980-02-03\
                     &phoneMobile=%2B1+555+0142+118&languageCode=en-US&sensitivityClass=NORMAL&step=confirm";
    let request = Request::post("/patients/new")
        .header("sec-fetch-site", "same-origin")
        .header("content-type", "application/x-www-form-urlencoded");
    let answer = visitor
        .send(request.body(kept_open.to_owned()).unwrap())
        .await;
    assert_eq!(answer.status(), 422);
    assert!(desk.api.asked().iter().all(|asked| asked.method == "GET"));

    visitor.tick("This is a different person");
    visitor.press(REGISTER).await;
    visitor.find(Role::AlertDialog);
    visitor.press(REGISTER).await;
    visitor
        .find(Role::Status)
        .says("Testina Wexampleson is in the practice under OR-775500");
    assert_eq!(desk.with_number("OR-775500").await.len(), 1);
}

#[tokio::test]
async fn whoever_was_born_on_the_same_day_is_compared_whatever_their_name_is() {
    let desk = desk().await;
    let testina = json!({ "mrn": "OR-100001", "givenName": "Testina", "familyName": "Patientsson",
        "birthDate": "1991-06-30", "phoneMobile": HOUSEHOLD });
    desk.has(testina).await;
    // Sixty people with "li" in their name stand before the one who is called that, and before her among those who were
    // born on her day.
    for number in 0..60 {
        let mrn = format!("OR-{}", 200_000 + number);
        let one = json!({ "mrn": mrn, "familyName": "Aliasson", "birthDate": "1991-06-30" });
        desk.has(one).await;
    }
    let li = json!({ "mrn": "OR-100002", "givenName": "Exampla", "familyName": "Li",
        "birthDate": "1980-05-02" });
    desk.has(li).await;
    let born = "Same date of birth";
    let mut visitor = desk.at("/patients/new").await;
    type Row<'a> = (&'a str, [&'a str; 4], bool, &'a [(&'a str, &'a [&'a str])]);
    let rows: [Row; 4] = [
        (
            "a family name with a letter wrong",
            ["Testina", "Patientson", "1991-06-30", HOUSEHOLD],
            true,
            &[(
                "OR-100001",
                &[
                    "Family name one letter apart",
                    "Same mobile number",
                    "Same given name",
                    born,
                ],
            )],
        ),
        (
            "a family name that is in many others",
            ["Exampla", "Li", "1980-05-02", ""],
            true,
            &[("OR-100002", &["Same family name", "Same given name", born])],
        ),
        (
            "another family name since the wedding",
            ["Exampla", "Testersen", "1980-05-02", ""],
            false,
            &[("OR-100002", &["Same given name", born])],
        ),
        (
            "somebody else who was born on that day",
            ["Verifia", "Testersen", "1980-05-02", ""],
            false,
            &[],
        ),
    ];
    for (what, [given, family, born, phone], is_held, expected) in rows {
        let shown = fills_in(&mut visitor, given, family, born, phone).await;
        let matches: Vec<(&str, Vec<&str>)> = shown
            .matches
            .iter()
            .map(|(mrn, why)| (mrn.as_str(), why.iter().map(String::as_str).collect()))
            .collect();
        let expected: Vec<_> = expected
            .iter()
            .map(|(mrn, why)| (*mrn, why.to_vec()))
            .collect();
        assert_eq!((shown.is_held, matches), (is_held, expected), "{what}");
    }
}

#[tokio::test]
async fn a_name_that_more_people_have_than_are_compared_is_said_to_be_one() {
    let (api, _, mut visitor) = stand_in().await;
    let title = "Not everybody was compared";
    let says = "There may be more people with a name like this or with this date of birth. Look for the full name in the patient list before registering.";
    let known = known();
    for (total, is_said) in [(known.len(), false), (known.len() + 1, true)] {
        practice_has(&api, &known, total);
        // None of them is like the first one, and somebody is like the second.
        for (given, family, similar) in [("Verifia", "Assertson", 0), ("Exampli", "Nullsson", 1)] {
            let shown = fills_in(&mut visitor, given, family, "1955-01-01", "").await;
            assert_eq!(shown.matches.len(), similar, "{family}");
            // An empty list is read out as a list, too.
            assert_eq!(visitor.all(Role::List).len(), similar, "{family}");
            assert!(!shown.is_held);
            let text = visitor.text();
            assert_eq!(text.contains(says), is_said, "{family} of {total}: {text}");
            let is_alone = is_said && similar == 0;
            assert_eq!(
                text.contains(title),
                is_alone,
                "{family} of {total}: {text}"
            );
        }
    }
    // It stops nobody.
    visitor.press(REGISTER).await;
    visitor.find(Role::AlertDialog);
}

#[tokio::test]
async fn somebody_who_is_only_similar_is_shown_without_interrupting() {
    let known = [patient(
        "OR-1",
        "Kaj",
        "Mockstrom",
        json!({ "birthDate": "1990-01-02" }),
    )];
    let (shown, mut visitor) = registers(&known, "Kai", "Mockstrom", "1991-02-17", "").await;
    assert!(!shown.is_held);
    visitor.find(Role::Heading.named("Similar records exist in the practice"));
    visitor.sees("These records look close. Check them before registering a new one.");
    visitor.finds_no(Role::Alert);
    visitor.finds_no("This is a different person");
    visitor.press(REGISTER).await;
    visitor.find(Role::AlertDialog);
}

#[tokio::test]
async fn somebody_can_be_registered_when_nobody_could_be_compared() {
    let (api, _, mut visitor) = stand_in().await;
    api.is_silent("GET", PATIENTS);
    api.says(
        "POST",
        PATIENTS,
        201,
        &patient("OR-775500", "Kai", "Mockstrom", json!({})),
    );
    visitor.open("/patients/new").await;
    visitor.fill("Given name", "Kai");
    visitor.fill("Family name", "Mockstrom");
    visitor.fill("Date of birth", "1991-02-17");
    visitor.fill("Mobile number", "+1 555 0142 900");
    visitor.leave("Mobile number").await;
    // No answer must not look like nobody.
    visitor.find(Role::Alert).says("the patient list");
    visitor.press(REGISTER).await;
    visitor.press(REGISTER).await;
    visitor
        .find(Role::Status)
        .says("Kai Mockstrom is in the practice under OR-775500");
}

#[tokio::test]
async fn who_is_certainly_there_holds_it_also_when_the_others_did_not_come() {
    let (api, _, mut visitor) = stand_in().await;
    let known = known();
    practice_has(&api, &known, known.len());
    let (family, born) = ("Nullsson", "1974-02-11");
    fills_in(&mut visitor, "Exampla", family, born, "").await;
    let last = api.took("GET", PATIENTS).address;
    assert!(last.contains("birthDate=1974-02-11"), "{last}");
    api.is_silent("GET", &last);
    let shown = fills_in(&mut visitor, "Exampla", family, born, "").await;
    assert!(shown.is_held, "{}", visitor.text());
    assert_eq!(shown.matches[0].0, "OR-100004");
    visitor.press(REGISTER).await;
    assert_eq!(visitor.status(), 422);
    visitor.finds_no(Role::AlertDialog);

    // Somebody who is only similar is shown and holds nothing, and the page says that there may be others.
    let shown = fills_in(&mut visitor, "Verifia", family, born, "").await;
    assert_eq!((shown.is_held, shown.matches.len()), (false, 1));
    visitor.sees("There may be more people with a name like this or with this date of birth.");
    // When the name finds nobody, nobody could be compared.
    practice_has(&api, &[], 0);
    api.is_silent("GET", &last);
    let shown = fills_in(&mut visitor, "Verifia", "Assertson", born, "").await;
    assert!(shown.matches.is_empty());
    visitor.find(Role::Alert).says("the patient list");
}

#[tokio::test]
async fn nobody_is_asked_for_by_a_single_letter() {
    let (api, _, mut visitor) = stand_in().await;
    practice_has(&api, &[], 0);
    visitor.open("/patients/new").await;
    visitor.fill("Family name", " N ");
    visitor.leave("Family name").await;
    let asked = api.asked();
    assert!(asked.iter().all(|asked| !asked.address.contains(PATIENTS)));
    visitor.fill("Family name", " No ");
    visitor.leave("Family name").await;
    let asked = api.took("GET", PATIENTS).address;
    assert!(
        asked.contains("q=No") && asked.contains("pageSize=50"),
        "{asked}"
    );
}

#[tokio::test]
async fn somebody_who_has_died_is_shown_with_the_age_that_they_reached() {
    let died = json!({ "birthDate": "1940-03-01", "deceasedAt": "2023-05-10T00:00:00.000Z" });
    let known = [patient("OR-100008", "Dea", "Testersen", died)];
    let (shown, visitor) = registers(&known, "Dea", "Testersen", "1940-03-01", "").await;
    assert!(shown.is_held, "{}", visitor.text());
    let item = visitor.find(Role::ListItem).text();
    assert!(item.contains("1 Mar 1940 · 83 y"), "{item}");
}
