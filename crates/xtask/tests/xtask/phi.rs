//! Telling the details of a real person from those of an invented one.
//!
//! What this check looks for may not stand in this file either. So whatever would be taken for real
//! has a `~` in it here, which is taken out before the check sees it. None of these numbers belongs
//! to anybody. They are arithmetic, and a check digit can only be tried with one that is right.

use crate::support::{Ran, Repository, xtask};
use openrunic_xtask::Failure;
use openrunic_xtask::phi::{Finding, Guard, run};
use openrunic_xtask::repo::root;
use std::sync::LazyLock;

/// A file in which contacts and names are looked for as well.
const FIXTURE: &str = "crates/clinic/tests/fixtures/patients.json";
/// A file in which only identifiers are.
const SOURCE: &str = "crates/clinic/src/patient.rs";

fn scan(text: &str, path: &str) -> Vec<Finding> {
    static GUARD: LazyLock<Guard> = LazyLock::new(|| Guard::new().unwrap());
    GUARD.scan(&text.replace('~', ""), path)
}

fn rules(text: &str, path: &str) -> Vec<&'static str> {
    scan(text, path)
        .iter()
        .map(|finding| finding.rule)
        .collect()
}

/// Every one of these is what the rule is there for, and in none of the others does any rule see
/// anything.
fn told_apart(rule: &str, real: &[&str], fine: &[&str], path: &str) {
    for text in real {
        assert_eq!(rules(text, path), [rule], "{text}");
    }
    for text in fine {
        assert_eq!(rules(text, path), [""; 0], "{text}");
    }
}

#[test]
fn a_social_security_number_counts_when_it_could_have_been_issued() {
    told_apart(
        "us-ssn",
        &[
            "const ssn = '123~-45-6789';",
            "123~ 45 6789",
            "001~-01-0001",
            "665~-45-6789",
            "667~-45-6789",
            "899~-99-9999",
            r#"{ "ssn": "123~456789" }"#,
            "SSN 123~456789",
            "social security 123~456789",
            "Social_Security-Number: 123~456789",
            "social\u{a0}security\u{a0}no 123~456789",
            "social-security 123~456789",
            "socialSecurityNo=123~456789",
            "ssn 100~200300",
            // Twelve characters may stand between the name of the field and the number.
            "ssn ..........~ 123~456789",
            "social security number ..........~ 123~456789",
        ],
        &[
            "000-00-0000",
            "000-45-6789",
            "666-45-6789",
            "900-45-6789",
            "999-99-9999",
            "123-00-6789",
            "123-45-0000",
            "ssn: 000000000",
            "ssn: 666123456",
            "ssn: 900123456",
            "ssn: 123006789",
            "ssn: 123450000",
            // Part of something longer, or too short.
            "1123-45-6789",
            "123-45-67890",
            "ssn: 1234567890",
            "ssn: 12345678",
            "ssn ........... 123456789",
            "ssn 0 123456789",
            "ssn 9 123456789",
            "ssnx 123456789",
            "lessn 123456789",
            "session 123456789",
            "123456789",
        ],
        SOURCE,
    );
}

#[test]
fn an_nhs_number_counts_when_its_check_digit_is_right_and_it_is_not_reserved() {
    told_apart(
        "nhs-number",
        &[
            "nhsNumber: '943~4765919',",
            "NHS no. 943~4765919",
            "nhs_num=943~4765919",
            "nhs\u{a0}number 943~4765919",
            "ünhs 943~4765919",
            "nhs 401~0232137",
            "nhs ..........~ 943~4765919",
            "nhs number ..........~ 943~4765919",
            "nhs-no ..........~ 943~4765919",
            "nhs_num ..........~ 943~4765919",
            "943 476~ 5919",
        ],
        &[
            "nhsNumber: '9434765918',",
            "nhsNumber: '943476591',",
            "nhsNumber: '94347659190',",
            "nhsNumber: '9990000018',",
            "999 000 0018",
            "943 476 5918",
            "9434765919",
            "943-476-5919",
            "1943 476 5919",
            "943 476 59190",
            "nhs ........... 9434765919",
            "nhs 0 9434765919",
            "nhs 9 9434765919",
            "nhsx 9434765919",
            "anhs 9434765919",
        ],
        SOURCE,
    );
}

/// "508 555 0137" is how an American phone number is written, and it happens to have the check digit
/// of an NHS number.
#[test]
fn a_phone_number_in_the_groups_of_an_nhs_number_is_not_one() {
    told_apart(
        "nhs-number",
        &[
            "ward 508 555~ 0137",
            "hotel 508 555~ 0137",
            "telex 508 555~ 0137",
            "subcell 508 555~ 0137",
            "cells 508 555~ 0137",
            "phone\n508 555~ 0137\nphone",
            // Here the field says that it is one.
            "nhs 508~5550137, by phone",
        ],
        &[
            "contactPhone: '508 555 0137',",
            "phoneMobile 508 555 0137",
            "508 555 0137 is a mobile",
            "MSISDN 508 555 0137",
            "Fax 508 555 0137",
            "tel 508 555 0137",
            "cell: 508 555 0137",
        ],
        SOURCE,
    );
    assert_eq!(scan("phone\n508 555~ 0137\nphone", SOURCE)[0].line, 2);
}

/// A card number that starts like this, with the check digit it needs.
fn card(start: &str, length: usize) -> String {
    let rest: String = "09"
        .chars()
        .cycle()
        .take(length - 1 - start.len())
        .collect();
    let digits = format!("{start}{rest}").into_bytes();
    let doubled = digits.iter().rev().enumerate().map(|(place, digit)| {
        let digit = u32::from(digit - b'0') * if place % 2 == 0 { 2 } else { 1 };
        digit / 10 + digit % 10
    });
    let check = (10 - doubled.sum::<u32>() % 10) % 10;
    format!("{start}{rest}{check}")
}

#[test]
fn a_card_number_counts_when_an_issuer_could_have_printed_it() {
    for (starts, length) in [
        (&["4"][..], 13),
        (&["4"], 16),
        (&["4"], 19),
        (
            &[
                "51", "55", "2221", "2229", "2230", "2299", "23", "26", "270", "2709", "271",
                "2720",
            ],
            16,
        ),
        (&["34", "37"], 15),
        (&["6011", "65", "644", "649"], 16),
        (&["300", "305", "36", "369", "38"], 14),
        (&["2131", "1800"], 15),
        (&["35"], 16),
        (&["62"], 16),
        (&["62"], 17),
        (&["62"], 18),
        (&["62"], 19),
    ] {
        for start in starts {
            let number = card(start, length);
            assert_eq!(rules(&number, SOURCE), ["payment-card"], "{number}");
            // Another check digit, and it is just a number.
            let last = number.bytes().last().unwrap() - b'0';
            let other = format!("{}{}", &number[..length - 1], (last + 1) % 10);
            assert_eq!(rules(&other, SOURCE), [""; 0], "{other}");
        }
    }
    for (start, length) in [
        ("4", 14),
        ("4", 15),
        ("50", 16),
        ("56", 16),
        ("2220", 16),
        ("2221", 17),
        ("2721", 16),
        ("33", 15),
        ("34", 16),
        ("6010", 16),
        ("643", 16),
        ("306", 14),
        ("37", 14),
        ("1801", 15),
        ("35", 15),
        ("62", 15),
        ("1", 16),
        ("9", 16),
    ] {
        let number = card(start, length);
        assert_eq!(rules(&number, SOURCE), [""; 0], "{number}");
    }
}

#[test]
fn a_card_number_may_be_written_in_groups_and_may_be_one_for_testing() {
    let grouped = "card: '4539 5787~ 6362-1486',";
    assert_eq!(
        scan(grouped, SOURCE),
        [Finding {
            rule: "payment-card",
            line: 1,
            // Without the spaces, so that the stars do not say how it was written.
            evidence: "45************86".into(),
            message: "payment card number passing the Luhn check with a real issuer prefix. Use a \
                      documented test card number instead."
                .into(),
            file: SOURCE.into(),
        }]
    );
    told_apart(
        "payment-card",
        // What stands next to it belongs to something else, such as the date when the card expires.
        &[
            "4539 5787~ 6362 1486 1234",
            "4539 5787~ 6362 1486 12/27",
            "4539-5787~-6362-1486 124",
            "4539578~763621486 124",
            "2026-01-01 4539578~763621486",
            "3400 009090~ 90903 12/27",
        ],
        &[
            "4111 1111 1111 1111 12/27",
            "x4539578763621486",
            "4539578763621486x",
            "card: '4242424242424242',",
            "card: '4111 1111 1111 1111',",
            "card: '4012888888881881',",
            "card: '4000056655665556',",
            "card: '4222222222222',",
            "card: '5555555555554444',",
            "card: '5105105105105100',",
            "card: '5200828282828210',",
            "card: '2223003122003222',",
            "card: '378282246310005',",
            "card: '371449635398431',",
            "card: '6011111111111117',",
            "card: '6011000990139424',",
            "card: '3056930009020004',",
            "card: '3566002020360505',",
            "card: '6200000000000005',",
            "card: '4539578763621487',",
            "card: '1234567812345670',",
            "controlNumber: '000100002',",
        ],
        FIXTURE,
    );
}

#[test]
fn an_address_counts_unless_its_domain_is_nobodys() {
    told_apart(
        "real-email",
        &[
            "email: 'a.okafor~@gmail.com',",
            "a.okafor~@nhs.uk",
            "first+last_1%~@gmail.com",
            // These only look like a reserved one.
            "a~@anexample.com",
            "a~@example.com.gmail.com",
            "a~@example.co.uk",
            "a~@latest.gmail.com",
            // The mailbox of somebody else at a domain that was looked at.
            "a~@mail.clinic.org",
            // Every letter and digit that a domain can have.
            "a~@AZaz-09.com",
            "a~@clinic.AZ",
            "a~@clinic.az",
        ],
        &[
            "email: 'a.okafor@demo.invalid',",
            "email: 'testina.patientsson@example.invalid',",
            "email: 'someone@example.org',",
            "someone@EXAMPLE.ORG",
            "someone@mail.example.com",
            "someone@example.net",
            "someone@example.edu",
            "someone@foo.test",
            "someone@foo.example",
            "someone@foo.localhost",
            "someone@foo~.local",
            "someone@localhost",
            "placeholder: 'you@clinic.org',",
            "Write to security@yosemitecrew.com.",
            // No domain is written like this.
            "someone@clinic",
            "someone@.clinic.com",
            "someone@clinic.x",
            "someone@clinic.com1",
        ],
        "SECURITY.md",
    );
    // All of it is taken for the address, or the stars would leave a piece of it out.
    let found = &scan("+A%Zaz.0_9+b-c~@gmail.com", FIXTURE)[0];
    assert_eq!(found.evidence, format!("A%{}om", "*".repeat(19)));
    let found = &scan("\n\nWrite to a.okafor~@gmail.com today.", FIXTURE)[0];
    assert_eq!(
        (found.line, found.evidence.as_str()),
        (3, "a.**************om")
    );
    assert_eq!(
        found.message,
        "email address on a non-reserved domain (gmail.com). Use example.com, example.org or a \
         .invalid address."
    );
}

#[test]
fn a_phone_number_counts_when_it_could_ring_somebody() {
    let written = |number: &&str| format!("  phoneMobile~: '{number}',");
    for real in [
        // North America.
        "+1 212 200 0000",
        "+12122000000",
        "1 (212) 200-0000",
        "2122000000",
        "2002000000",
        "2122009999",
        "9892000000",
        "2125550099",
        "2125550200",
        "2125560150",
        // The United Kingdom.
        "+447911123456",
        "447911123456",
        "07911 123456",
        "+44 1865 00000",
        "01865 000000",
        "02071234567",
        "03001234567",
        "07700 901000",
    ] {
        assert_eq!(rules(&written(&real), FIXTURE), ["real-phone"], "{real}");
    }
    for fine in [
        "+15550100482",
        "5085550137",
        "2125550100",
        "+12125550199",
        // No area code or exchange is like these.
        "1992000000",
        "2902000000",
        "2112000000",
        "2121990000",
        // Kept for drama and documentation.
        "+447700900123",
        "07700 900999",
        "02079460123",
        "01632 960000",
        "0113 496 0000",
        "0114 496 0000",
        "0115 496 0000",
        "0116 496 0000",
        "0117 496 0000",
        "0118 496 0000",
        "0121 496 0000",
        "0808 157 0000",
        "03069 990000",
        "09098 790000",
        // Too short, too long, or from somewhere this check does not know.
        "+15550100",
        "+1 212 200 00000",
        "+2122000000",
        "+4418650000",
        "079111234567",
        "0186500000000",
        "0800 1111111",
        "+81312345678",
        "+33 1 23 45 67 89",
    ] {
        assert_eq!(rules(&written(&fine), FIXTURE), [""; 0], "{fine}");
    }
}

#[test]
fn a_phone_number_is_known_by_the_name_of_its_field() {
    told_apart(
        "real-phone",
        &[
            "phone~: '+1 212 200 0000'",
            r#""telephone"~: "+1 212 200 0000""#,
            "tel~ = '+1 212 200 0000'",
            "Mobile~: '+1 212 200 0000'",
            "cellNumber~='+1 212 200 0000'",
            "msisdn~: '12122000000'",
            "faxHome~ :\n'+1 212 200 0000'",
            "phone~: ' +1 212 200 0000 '",
            "'phone'~: '+1 212 200 0000'",
            "faxAZ~: '+1 212 200 0000'",
            &format!("phone~: '{:25}'", "+1 212 200 0000"),
            "phone~: Some(\"+1 212 200 0000\".to_owned())",
            "phone~: String::from(\"+1 212 200 0000\")",
            "phone_mobile~: '+1 212 200 0000'",
            "contactPhone~: '+1 212 200 0000'",
        ],
        &[
            "extension: '+1 212 200 0000'",
            "hotel: '+1 212 200 0000'",
            "miscellany: '+1 212 200 0000'",
            "phone +1 212 200 0000",
            // Longer than any number, on two lines, and in two pieces.
            &format!("phone: '{:26}'", "+1 212 200 0000"),
            "phone~: '+1 212\n200 0000'",
            "phone: '+1 212' '200 0000'",
            "phone: \"+1 212\" \"200 0000\"",
        ],
        FIXTURE,
    );
    let found = &scan("a\nphone~: '+1 212 200 0000'", FIXTURE)[0];
    assert_eq!(
        (found.line, found.evidence.as_str()),
        (2, "+1***********00")
    );
    assert_eq!(
        found.message,
        "phone number outside the reserved test ranges. Use NANP 555-0100 to 555-0199, or the \
         Ofcom drama ranges for UK numbers."
    );
}

/// These lines as a file of invented patients.
fn lines(lines: &[&str]) -> String {
    lines.join("\n")
}

#[test]
fn a_name_counts_next_to_a_date_of_birth() {
    let patient = lines(&[
        "const patient = {",
        "  familyName: 'Runeberg',",
        "  givenNames: ['Astrid', 'Maja'],",
        "  birthDate~: '1984-06-02',",
        "};",
    ]);
    assert_eq!(
        scan(&patient, FIXTURE),
        [Finding {
            rule: "name-with-dob",
            line: 4,
            evidence: "Ru****************ja".into(),
            message: "a name sits next to a date of birth and carries no synthetic marker. Name \
                      fixture identities so they cannot be mistaken for a real person, the way \
                      Testina Patientsson is."
                .into(),
            file: FIXTURE.into(),
        }]
    );
    // Source code has fields of these names all over it.
    assert_eq!(scan(&patient, SOURCE), []);
}

#[test]
fn a_name_is_known_by_the_name_of_its_field() {
    for name in [
        "name",
        "names",
        "givenName",
        "given_names",
        "familyName",
        "family_name",
        "firstName",
        "first_name",
        "lastName",
        "last_name",
        "fullName",
        "surname",
        "sur_name",
        "patientName",
        "preferredName",
        "middle_name",
        "given",
        "family",
        "FAMILY",
    ] {
        for birth in [
            "birthDate",
            "birth_date",
            "dateOfBirth",
            "date_of_birth",
            "DOB",
        ] {
            for text in [
                format!("{name}: 'Marisol Quintero', {birth}~: '1984-03-11'"),
                format!(r#"{{"{name}" : "Marisol Quintero", "{birth}"~ : "1984-03-11"}}"#),
                format!("{{'{name}' : 'Marisol Quintero', '{birth}'~ : '1984-03-11'}}"),
                format!("{birth}~ = \"1984-03-11\"\n{name}=\n['Marisol Quintero']"),
                // The value of a field in Rust is often inside of something.
                format!(
                    "{name}: Some(\"Marisol Quintero\".to_owned()), {birth}~: day(1984, 3, 11)"
                ),
                format!("{name}: vec![\"Marisol\".into(), \"Quintero\".into()], {birth}~: day"),
                format!("{name}: &[\"Marisol\", \"Quintero\"], {birth}~: day"),
                format!("{name}: PersonName::new(\"Quintero\", \"Marisol\"), {birth}~: day"),
            ] {
                assert_eq!(rules(&text, FIXTURE), ["name-with-dob"], "{text}");
            }
        }
    }
    told_apart(
        "name-with-dob",
        &[],
        &[
            "clinicName: 'Marisol Quintero', birthDate~: '1984-03-11'",
            "name: 'Marisol Quintero', birthDates~: '1984-03-11'",
            "name: 'Marisol Quintero', birthDate '1984-03-11'",
            "name: 'Marisol Quintero'",
            "birthDate~: '1984-03-11'",
        ],
        FIXTURE,
    );
}

#[test]
fn an_invented_name_says_so_in_either_half() {
    told_apart(
        "name-with-dob",
        &[
            "['Marisol', 'Quintero'~, '1984-03-11', 'FEMALE'],",
            r#"["Marisol" , "Quintero"~ ,"1984-03-11"]"#,
            r#"('Marisol', "O'Hara"~, '1984-03-11')"#,
            "('Anne-Marie', 'O'Hara'~, '1984-03-11')",
        ],
        &[
            "name: 'Testina Patientsson', dateOfBirth: '1984-03-11',",
            "family: 'Quintero', given: ['TESTINA'], dob: '1984-03-11',",
            "family: 'Nullsson', given: ['Marisol'], dob: '1984-03-11',",
            "['Testina', 'Quintero', '1991-04-17', 'FEMALE'],",
            "['Quinta', 'Examplebury', '2000-08-21', 'FEMALE'],",
            "['Stubbert', 'Cassidental', '1961-11-15', 'MALE'],",
            // Quotes that do not match, and what is no date.
            "['Marisol\", 'Quintero', '1984-03-11'],",
            "['Marisol', 'Quintero', '1984-03'],",
        ],
        FIXTURE,
    );
    // There is no shorter one, and it is not shown in full either.
    let shortest = &scan("['Al', 'Bo'~, '1984-03-11']", FIXTURE)[0];
    assert_eq!(shortest.evidence, "Al*Bo");
    let found = &scan("rows = [\n['Marisol', 'Quintero'~, '1984-03-11'],", FIXTURE)[0];
    assert_eq!(
        (found.line, found.evidence.as_str()),
        (2, "Ma************ro")
    );
    assert_eq!(
        found.message,
        "a name/name/date-of-birth tuple carries no synthetic marker. Name fixture identities so \
         they cannot be mistaken for a real person, the way Testina Patientsson is."
    );
}

#[test]
fn a_name_in_a_row_has_two_to_twenty_five_letters_hyphens_and_apostrophes() {
    let long = "Quintero".repeat(4);
    for (one, other, is_found) in [
        ("AZaz", "zaZA", true),
        ("O'Hara-Az", "Mc'Ann-Za", true),
        ("Ángel", "Núñez", true),
        ("O’Hara", "Quintero", true),
        ("Al", &long[..25], true),
        ("Al", &long[..26], false),
        ("Marisol", "Q", false),
        ("Marisol", "Qu1ntero", false),
        ("Marisol", "Van Berg", false),
    ] {
        let expected: &[&str] = if is_found { &["name-with-dob"] } else { &[] };
        for (given, family) in [(one, other), (other, one)] {
            for quote in ["'", "\""] {
                let row =
                    [given, family, "1909-09-09"].map(|value| format!("{quote}{value}{quote}"));
                let row = row.join("~, ");
                assert_eq!(rules(&row, FIXTURE), expected, "{row}");
            }
        }
    }
}

/// Every invented patient in this repository is known by one of these, so none of them may go.
#[test]
fn any_one_of_these_says_that_a_name_is_invented() {
    for given in [
        "Anonymia",
        "Assertine",
        "Barric",
        "Baseline",
        "Bazzo",
        "Blankson",
        "Canonico",
        "Demosson",
        "Dummerson",
        "Emptyman",
        "Exampla",
        "Fakenham",
        "Fictitia",
        "Fixturesson",
        "Foolan",
        "Ipsumi",
        "Loremi",
        "Mockford",
        "Nemolin",
        "Nobodysson",
        "Noonesson",
        "Notrealia",
        "Nullsson",
        "Patientsdotter",
        "Personne",
        "Placeholda",
        "Prototypa",
        "Quxley",
        "Redacta",
        "Regressa",
        "Rehearsa",
        "Sampleton",
        "Sandboxa",
        "Seedorf",
        "Simula",
        "Specimena",
        "Stubbert",
        "Suitela",
        "Syntha",
        "Testina",
        "Trialda",
        "Unknownsson",
        "Verifa",
    ] {
        let text = format!("name: '{given} Quintero', birthDate~: '1984-03-11'");
        assert_eq!(rules(&text, FIXTURE), [""; 0], "{given}");
    }
}

#[test]
fn a_piece_of_a_name_is_nobody() {
    for (names, is_somebody) in [
        ("name: 'Marisol Quintero'", true),
        ("family: 'Pat', given: 'Tess'", true),
        ("family: 'Van Der Berg'", true),
        ("family: 'O’Brien', given: 'Al'", true),
        ("name: 'Bo O’Brien'", true),
        // Other quotes and other letters are in a name as well.
        ("family: \"O'Hara\", given: 'Al'", true),
        ("name: \"Bo O'Hara\"", true),
        ("given: [\"D'Arcy\", 'Jo']", true),
        ("family: 'Müller', given: 'Jörg'", true),
        ("name: 'Émile Zappa'", true),
        ("family: 'Paz', given: 'José'", true),
        ("name: ' Marisol Quintero '", true),
        ("given: ['Jo', \"Anne-Marie\"]", true),
        // An initial does not hide what comes after it.
        ("given: ['A', 'Marisol'], family: 'Quintero'", true),
        // One surname, and two beginnings of a name in a search.
        ("familyName: 'Bravo'", false),
        ("familyName: 'Anne-Marie'", false),
        ("family: 'Pat', given: 'Tes'", false),
        ("name: 'A Bo'", false),
        // An order to sort by, a name in capitals, and what is not a name at all.
        ("family: 'desc', given: 'ascending'", false),
        ("family: 'SAMUEL', given: 'QUINTERO'", false),
        ("name: 'Marisol 2nd'", false),
        ("name: 'Marisol  Quintero'", false),
        ("name: 'Marisol Quintero-'", false),
        ("name: 'marisol Quintero'", false),
        ("name: 'émile Zappa'", false),
        ("family: 'ÉMILE', given: 'MÜLLER'", false),
        ("name: ''", false),
    ] {
        let text = format!("{names}, birthDate~: '1984-03-11'");
        let expected: &[&str] = if is_somebody { &["name-with-dob"] } else { &[] };
        assert_eq!(rules(&text, FIXTURE), expected, "{names}");
    }
}

/// Whoever writes the file that is checked decides how long this takes. A check that a fixture can
/// hang is one that a change can switch off.
#[test]
fn a_value_that_almost_reads_as_a_name_takes_no_time() {
    let started = std::time::Instant::now();
    for nearly in ["a-".repeat(28), " Bc".repeat(19), "a".repeat(58)] {
        let field = format!("name: 'A{nearly}!', ").repeat(20);
        assert_eq!(rules(&format!("{field}birthDate~: 1"), FIXTURE), [""; 0]);
    }
    assert!(started.elapsed().as_secs() < 5);
}

#[test]
fn nobody_has_a_name_of_more_than_sixty_characters_or_two_hundred_of_them() {
    let name = |length: usize| format!("Marisol Q{}", "u".repeat(length - 9));
    let list = |length: usize| format!("['Marisol Quintero'{}]", " ".repeat(length - 18));
    for (value, is_found) in [
        (format!("'{}'", name(60)), true),
        (format!("'{}'", name(61)), false),
        (list(200), true),
        (list(201), false),
    ] {
        let expected: &[&str] = if is_found { &["name-with-dob"] } else { &[] };
        assert_eq!(
            rules(&format!("name: {value}, dob~: 1"), FIXTURE),
            expected,
            "{value}"
        );
    }
}

#[test]
fn a_long_identity_is_shown_by_its_first_sixty_characters() {
    let names = "'Marisol Quintero', ".repeat(4);
    let found = scan(&format!("names: [{names}], dob~: 1"), FIXTURE);
    // The sixtieth is the first letter of the last surname.
    assert_eq!(found[0].evidence, format!("Ma{} Q", "*".repeat(56)));
}

/// A search for patients has the fields of a patient.
#[test]
fn a_search_is_not_a_patient() {
    let query = lines(&[
        "const parsed = patientListQuery.parse({",
        "  family: 'Quintero',",
        "  given: 'Marisol',",
        "  birthDate~: '1994-03-02',",
        "  sort: 'birthDate',",
        "  order: 'desc',",
        "});",
    ]);
    assert_eq!(scan(&query, FIXTURE), []);
    for word in [
        "sort",
        "order",
        "orderBy",
        "order_by",
        "_sort",
        "_count",
        "page",
        "pageSize",
        "page_size",
        "offset",
        "limit",
    ] {
        for field in [
            format!("{word}: 1"),
            format!(r#""{word}" = 1"#),
            format!("'{word}' : 1"),
        ] {
            let text = format!("name: 'Marisol Quintero', birthDate~: '1984-03-11', {field}");
            assert_eq!(scan(&text, FIXTURE), [], "{text}");
        }
    }
    for other in [
        "border: 1",
        "sorted: 1",
        "pages: 1",
        "Limit: 1",
        "in order",
        "count: 1",
    ] {
        let text = format!("name: 'Marisol Quintero', birthDate~: '1984-03-11', {other}");
        assert_eq!(rules(&text, FIXTURE), ["name-with-dob"], "{text}");
    }
    let order_by = lines(&[
        "expect(patientOrderBy(base)).toEqual([",
        "  { familyName: 'asc' },",
        "  { givenName: 'asc' },",
        "  { sort: 'birthDate' },",
        "]);",
    ]);
    assert_eq!(scan(&order_by, FIXTURE), []);
}

/// Otherwise the family name of one patient and the date of birth of the next are a person nobody
/// wrote about.
#[test]
fn a_record_ends_at_a_closing_bracket() {
    let rows = lines(&[
        "dataset.patients.push(",
        "  makePatientRow({",
        "    familyName: 'Bravo',",
        "    birthDate~: new Date('1990-01-01T00:00:00.000Z'),",
        "  }),",
        "  makePatientRow({",
        "    familyName: 'Alpha',",
        "    birthDate~: new Date('2000-01-01T00:00:00.000Z'),",
        "  })",
        ");",
    ]);
    assert_eq!(scan(&rows, FIXTURE), []);
    for end in ["}", "  ],", "\t)"] {
        let before = lines(&["family: 'Quintero',", end, "given: 'Marisol',", "dob~: 1"]);
        assert_eq!(scan(&before, FIXTURE), [], "{end}");
        let after = lines(&["dob~: 1", "given: 'Marisol',", end, "family: 'Quintero',"]);
        assert_eq!(scan(&after, FIXTURE), [], "{end}");
    }
    let open = lines(&[
        "family: 'Quintero',",
        "}, {",
        "given: 'Marisol',",
        "dob~: 1",
    ]);
    assert_eq!(scan(&open.replace("}, {", "[ {"), FIXTURE).len(), 1);
}

#[test]
fn a_name_is_looked_for_six_lines_up_and_six_lines_down() {
    let name = "name: 'Marisol Quintero'";
    for (between, found) in [(0, 1), (5, 1), (6, 0)] {
        let between = "\n".repeat(between + 1);
        for text in [
            format!("{name}{between}dob~: 1"),
            format!("dob~: 1{between}{name}"),
        ] {
            assert_eq!(scan(&text, FIXTURE).len(), found, "{text:?}");
        }
    }
}

#[test]
fn every_line_of_a_file_of_json_lines_is_somebody_else() {
    let row = |given: &str, family: &str| {
        format!(
            r#"{{"Patient":{{"givenName":"{given}","familyName":"{family}","birthDate"~:"1984-03-11"}}}}"#
        )
    };
    let rows = [
        row("Testina", "Patientsson"),
        row("Marisol", "Quintero"),
        row("Exampla", "Testperson"),
        row("", "Quintero"),
        row("Marisol", ""),
    ];
    let found = scan(&rows.join("\n"), "crates/clinic/seed/demo.jsonl");
    assert_eq!(
        found.iter().map(|found| found.line).collect::<Vec<_>>(),
        [2]
    );
}

#[test]
fn a_byte_order_mark_is_a_space() {
    let text = "name\u{feff}: 'Marisol Quintero',\ndob\u{feff}~: 1\n\u{feff}}";
    assert_eq!(rules(text, FIXTURE), ["name-with-dob"]);
    // It does not hold the groups of a number together, or these two would be one that nobody issued.
    let cards = format!("{}\u{feff}{}", card("4", 16), card("34", 15));
    assert_eq!(rules(&cards, SOURCE), ["payment-card", "payment-card"]);
    assert_eq!(rules("123\u{feff}45\u{feff}6789", SOURCE), [""; 0]);
}

/// The clinical codes and the addresses that source code and fixtures are full of.
#[test]
fn codes_and_canonical_addresses_are_left_alone() {
    let codes = lines(&[
        "const CPT_SYSTEM = 'http://www.ama-assn.org/go/cpt';",
        "const LOINC_SYSTEM = 'http://loinc.org';",
        "const SNOMED_SYSTEM = 'http://snomed.info/sct';",
        "system: 'http://hl7.org/fhir/sid/us-ssn',",
        "['J45.909', 'Unspecified asthma, uncomplicated', '195967001'],",
        "npi: '1999999968',",
        "taxonomyCode: '207Q00000X',",
    ]);
    assert_eq!(scan(&codes, FIXTURE), []);
}

#[test]
fn contacts_and_names_are_looked_for_where_patients_are_made_up() {
    let contact = "phone~: '+1 212 200 0000'";
    for path in [
        "packages/database/src/seed/data.ts",
        "crates/database/seeds/demo.sql",
        "crates/x12/tests/fixtures/837p-single-line.edi",
        "crates/x12/tests/x12/inputs.rs",
        "fixture/a.json",
        "a/__fixtures__/a.json",
        "apps/api/src/__tests__/fhir.ts",
        "a/__mocks__/a.ts",
        "a/mock/a.ts",
        "mocks/a.ts",
        "a/__snapshots__/a.txt",
        "a/testdata/a.txt",
        "a/test-data/a.txt",
        "a/screenshot/a.svg",
        "a/screenshots/a.svg",
        "src/a.test.ts",
        "src/a.spec.jsx",
        "packages/ui/src/components/Input/Input.stories.tsx",
        "src/a.test.mjs",
        "src/a.test.cts",
        "apps/portal/src/lib/api/fixtures.ts",
        "src/patient-fixture.js",
        "src/a.snap",
        "docs/compliance.md",
        "docs/deep/er.txt",
        "CONTRIBUTING.md",
    ] {
        assert_eq!(rules(contact, path), ["real-phone"], "{path}");
    }
    for path in [
        "packages/fhir/src/patient.ts",
        "apps/api/src/fhir/search.ts",
        "crates/x12/src/claim.rs",
        "crates/x12/README.md",
        "src/docs/a.ts",
        "src/seed.ts",
        "src/tests.rs",
        "src/reseed/a.ts",
        "src/a.test.rs",
        "src/a.snap.ts",
        "src/contest.ts",
        "src/a.test.tsxx",
        "README.md.txt",
    ] {
        assert_eq!(rules(contact, path), [""; 0], "{path}");
    }
}

/// A name of a field says nothing in a file that has no fields.
#[test]
fn names_are_looked_for_in_files_with_fields() {
    let patient = "name: 'Marisol Quintero', birthDate~: '1984-03-11'";
    for (extension, count) in [
        ("rs", 1),
        ("ts", 1),
        ("tsx", 1),
        ("js", 1),
        ("jsx", 1),
        ("mjs", 1),
        ("cjs", 1),
        ("json", 1),
        ("jsonl", 1),
        ("yaml", 1),
        ("yml", 1),
        ("csv", 1),
        ("md", 1),
        ("MD", 1),
        ("snap", 1),
        ("edi", 0),
        ("txt", 0),
        ("sql", 0),
    ] {
        let path = format!("docs/patients.{extension}");
        assert_eq!(scan(patient, &path).len(), count, "{path}");
    }
    assert_eq!(scan(patient, "docs/md"), []);
}

#[test]
fn findings_come_in_the_order_of_the_lines() {
    let text = lines(&[
        "write to a.okafor~@gmail.com",
        "ssn 123~456789",
        "card 4539 5787~ 6362 1486, ssn 123~-45-6789, or a.okafor~@gmail.com",
    ]);
    let found = scan(&text, FIXTURE);
    let found: Vec<_> = found.iter().map(|found| (found.line, found.rule)).collect();
    assert_eq!(
        found,
        [
            (1, "real-email"),
            (2, "us-ssn"),
            (3, "us-ssn"),
            (3, "payment-card"),
            (3, "real-email"),
        ]
    );
}

/// A number that could have been issued, put together here so that it stands in no file.
fn number() -> String {
    "123~-45-6789".replace('~', "")
}

fn found(result: Result<(), Failure>) -> String {
    match result {
        Err(Failure::Found(what)) => what,
        other => panic!("{other:?}"),
    }
}

fn could_not(result: Result<(), Failure>) -> String {
    match result {
        Err(Failure::CouldNotRun(why)) => why,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_clean_repository_is_said_to_be_clean() {
    let made = Repository::new()
        .with("src/a.rs", "000-00-0000")
        .with("empty", "");
    let clean = Ran {
        code: Some(0),
        out: "phi-guard: clean - no PHI-shaped values found in scope.\n".into(),
        err: String::new(),
    };
    assert_eq!(xtask(made.path(), &["phi"], &[]), clean);
    let ran = xtask(made.path(), &["phi", "--json"], &[]);
    assert_eq!((ran.code, ran.err.as_str()), (Some(0), ""));
    assert_eq!(ran.out, "{\n  \"findings\": []\n}\n");
}

#[test]
fn what_was_found_is_listed_with_its_place_and_without_its_value() {
    let made = Repository::new()
        .with("src/a.rs", format!("\n{}\n", number()))
        .with(
            "docs/ünder.md",
            format!("ssn: {}", number().replace('-', "")),
        );
    let message = "Fixtures must use the never-issued ranges: area 000, 666 or 900-999.";
    let ran = xtask(made.path(), &["phi"], &[]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(1), ""));
    assert_eq!(
        ran.err,
        format!(
            "phi-guard: 2 finding(s)\n\n  \
             docs/ünder.md:1  [us-ssn]\n    \
             structurally valid US Social Security number in an SSN-keyed field. {message}\n    \
             evidence (redacted): 12*****89\n\n  \
             src/a.rs:2  [us-ssn]\n    \
             structurally valid US Social Security number. {message}\n    \
             evidence (redacted): 12*******89\n\n\
             Synthetic data only: see the \"Synthetic data only\" section of CONTRIBUTING.md.\n"
        )
    );
    let ran = xtask(made.path(), &["phi", "src/a.rs", "--json"], &[]);
    assert_eq!(
        (ran.code, ran.err.as_str()),
        (Some(1), "phi-guard: 1 finding(s)\n")
    );
    assert_eq!(
        ran.out,
        format!(
            r#"{{
  "findings": [
    {{
      "rule": "us-ssn",
      "line": 2,
      "evidence": "12*******89",
      "message": "structurally valid US Social Security number. {message}",
      "file": "src/a.rs"
    }}
  ]
}}
"#
        )
    );
}

#[test]
fn what_is_generated_vendored_or_binary_is_not_read() {
    let mut made = Repository::new();
    for path in [
        "apps/web/node_modules/pkg/index.js",
        "dist/a.js",
        "a/build/a.js",
        "a/.next/a.js",
        "coverage/a.info",
        "a/.turbo/a.log",
        "out/a.html",
        "pnpm-lock.yaml",
        "packages/database/src/generated/prisma/client.ts",
        "security/sbom/web.json",
        "scripts/ci/phi-guard.mjs",
        "scripts/ci/phi-guard.test.mjs",
        "packages/ui/src/assets/logo.PNG",
    ] {
        made = made.with(path, number());
    }
    let made = made.with("a.bin", format!("{}\0", number()));
    assert_eq!(run(made.path(), &[]), Ok(()));

    let read = [
        ".png",
        "a/dist",
        "a/packages/database/src/generated/a.ts",
        "a/pnpm-lock.yaml",
        "a/scripts/ci/phi-guard.mjs",
        "a/security/sbom/web.json",
        "builds/a.js",
        "pnpm-lock.yaml.txt",
        "rebuild/a.js",
        "scripts/ci/phi-guard.mjs.txt",
        "scripts/ci/phi-guardian.mjs",
    ];
    let mut made = made;
    for path in read {
        made = made.with(path, number());
    }
    let report = found(run(made.path(), &[]));
    let files = report
        .lines()
        .filter_map(|line| line.strip_prefix("  ")?.strip_suffix(":1  [us-ssn]"));
    assert_eq!(files.collect::<Vec<_>>(), read);
}

#[test]
fn a_picture_a_font_and_a_film_are_not_read() {
    let made = Repository::new();
    let endings =
        "png jpg jpeg gif webp avif ico pdf woff woff2 ttf otf eot zip gz tgz mp4 webm wasm";
    let names: Vec<_> = endings
        .split(' ')
        .map(|ending| format!("a.{ending}"))
        .collect();
    for name in &names {
        std::fs::write(made.path().join(name), number()).unwrap();
    }
    assert_eq!(run(made.path(), &names), Ok(()));
}

/// It is what is on the disk that is read, so that somebody can look before they stage anything.
#[test]
fn a_file_that_was_edited_or_deleted_is_read_as_it_is_now() {
    let made = Repository::new()
        .with("a.md", number())
        .with("b/c.md", number());
    std::fs::write(made.path().join("a.md"), "nothing").unwrap();
    std::fs::remove_dir_all(made.path().join("b")).unwrap();
    assert_eq!(run(made.path(), &[]), Ok(()));
    // The folder is a file now, so what was in it is gone too.
    std::fs::write(made.path().join("b"), "nothing").unwrap();
    assert_eq!(run(made.path(), &[]), Ok(()));
    std::fs::write(made.path().join("a.md"), number()).unwrap();
    assert!(found(run(made.path(), &[])).contains("  a.md:1  [us-ssn]\n"));
}

#[test]
fn a_file_of_more_than_two_megabytes_is_not_read() {
    let most = 2 * 1024 * 1024;
    let full = format!("{}{}", number(), " ".repeat(most - number().len()));
    let made = Repository::new().with("a.txt", &full);
    assert!(found(run(made.path(), &[])).contains("a.txt:1"));
    assert_eq!(run(made.with("a.txt", full + " ").path(), &[]), Ok(()));
}

/// It is Latin-1, say. What can be read of it is read.
#[test]
fn a_file_that_is_not_utf8_is_read_all_the_same() {
    let made = Repository::new().with("a.txt", [b"caf\xe9 ", number().as_bytes()].concat());
    assert!(found(run(made.path(), &[])).contains("a.txt:1"));
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_does_not_count_as_clean() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let made = Repository::new().with("a/b.md", "nothing");
    // It points at itself, so there is no end to following it.
    std::fs::remove_file(made.path().join("a/b.md")).unwrap();
    symlink("b.md", made.path().join("a/b.md")).unwrap();
    assert!(could_not(run(made.path(), &[])).contains("a/b.md: "));

    let made = Repository::new().with("a.md", number());
    let file = made.path().join("a.md");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    // Whoever may read everything reads this too, and then finds it.
    match run(made.path(), &[]) {
        Err(Failure::CouldNotRun(why)) => assert!(why.contains("a.md: "), "{why}"),
        other => assert!(found(other).contains("a.md:1")),
    }
}

/// Which rules a file has to pass depends on where it is, so it is looked up from the top of the
/// repository, however it was named.
#[test]
fn a_named_file_is_judged_by_its_place_in_the_repository() {
    let contact = "phone~: '+1 212 200 0000'".replace('~', "");
    let made = Repository::new()
        .with("docs/a.md", &contact)
        .with("b.md", number());
    let absolute = made.path().join("docs/a.md").display().to_string();
    for named in ["docs/a.md", "./docs/a.md", "docs/../docs/a.md", &absolute] {
        let found = found(run(made.path(), &[named.to_owned()]));
        assert!(found.contains("  docs/a.md:1  [real-phone]\n"), "{found}");
        assert!(!found.contains("b.md"), "{found}");
    }
    let both = found(run(made.path(), &["b.md".into(), "docs/a.md".into()]));
    assert!(
        both.starts_with("phi-guard: 2 finding(s)\n\n  b.md:1 "),
        "{both}"
    );
}

/// It would be called clean, and nobody would have read it.
#[test]
fn a_name_that_leads_to_no_file_is_refused() {
    let elsewhere = Repository::new().with("a.md", "nothing");
    let outside = elsewhere.path().join("a.md").display().to_string();
    let made = Repository::new().with("docs/a.md", "nothing");
    for named in ["docs/b.md", "docs", "a.md", ".", &outside] {
        assert_eq!(
            could_not(run(made.path(), &["docs/a.md".into(), named.to_owned()])),
            format!("there is no file {named}, looking from the top of the repository")
        );
    }
}

#[test]
fn an_option_there_is_not_is_refused() {
    let made = Repository::new().with("a.md", "nothing");
    let ran = xtask(made.path(), &["phi", "--jsonl"], &[]);
    assert_eq!((ran.code, ran.out.as_str()), (Some(2), ""));
    assert_eq!(
        ran.err,
        "phi could not run: there is no option --jsonl. The one there is, is --json, and anything \
         else names a file\n"
    );
}

/// Whatever the rules do one at a time, this repository has to pass all of them.
///
/// When it does not, a fixture has to change, or a rule does, with a test. It is never this test.
#[test]
fn this_repository_is_clean() {
    assert_eq!(run(&root().unwrap(), &[]), Ok(()));
}
