//! What openrunic says, with the values in it.

use openrunic_i18n::{
    Language::{self, En, Es},
    Message, TEXTS, counted, message, say, search_words,
};

#[test]
fn a_text_comes_in_the_language_it_is_asked_for_in() {
    assert_eq!(say!(En, "shell.skipToContent"), "Skip to content");
    assert_eq!(say!(Es, "shell.skipToContent"), "Saltar al contenido");
    assert_eq!(say!(Es, "nav.patients"), "Pacientes");
    let degraded = say!(En, "downtime.degraded.title");
    assert_eq!(degraded, "Read-only: records cannot be saved");
}

/// A label without words does not look broken, and the value beside it belongs to nothing.
#[test]
fn a_text_that_a_language_lacks_comes_in_the_source_and_is_counted() {
    assert_eq!(say!(Es, "chart.tab.summary"), "Summary");
    assert!(Es.coverage().missing.contains(&"chart.tab.summary"));
    assert!(!Es.coverage().missing.contains(&"nav.patients"));
}

#[test]
fn a_value_stands_where_its_place_is() {
    let name = "A. Okafor";
    assert_eq!(
        say!(En, "shell.signedInAs", name = name),
        "Signed in as A. Okafor"
    );
    assert_eq!(
        say!(Es, "shell.signedInAs", name = name),
        "Sesión iniciada como A. Okafor"
    );
}

#[test]
fn values_find_their_places_by_name_and_not_by_order() {
    let text = |hours: &str| {
        let minutes = "5";
        say!(
            En,
            "common.elapsed.hoursMinutes",
            minutes = minutes,
            count = hours
        )
    };
    assert_eq!(text("2"), "2 h 5 min");
}

/// Whatever somebody is called, it is their name and no instruction.
#[test]
fn a_value_comes_out_as_it_went_in() {
    for name in ["", "{name}", "{ name }", "$&", "\\u0041", "<b>", "😀"] {
        assert_eq!(
            say!(En, "shell.signedInAs", name = name),
            format!("Signed in as {name}")
        );
    }
}

#[test]
fn a_table_can_hold_what_will_be_said() {
    const TITLES: [Message; 2] = [message!("nav.patients"), message!("nav.schedule")];
    assert_eq!(TITLES.map(|title| Es.text(title)), ["Pacientes", "Agenda"]);
    const LONG_AGO: Message<2> = message!("common.elapsed.hoursMinutes", count, minutes);
    assert_eq!(Es.fill(LONG_AGO, ["2", "5"]), "2 h 5 min");
}

/// This is what the compiler says to whoever writes such a page. Without its value the sentence
/// would still read well, and be wrong.
#[test]
fn a_text_with_other_values_than_its_own_is_refused() {
    fn made<const VALUES: usize>(
        name: &str,
        values: [&'static str; VALUES],
    ) -> Result<Message<VALUES>, &'static str> {
        let text = TEXTS.iter().find(|text| text.name == name).unwrap();
        Message::new(text, values)
    }
    fn refusal<const VALUES: usize>(name: &str, values: [&'static str; VALUES]) -> &'static str {
        made(name, values).unwrap_err()
    }
    let accepted = made("common.elapsed.hoursMinutes", ["minutes", "count"]).unwrap();
    assert_eq!(En.fill(accepted, ["5", "2"]), "2 h 5 min");
    let takes_a_name = "shell.signedInAs takes {name}";
    assert_eq!(refusal("shell.signedInAs", []), takes_a_name);
    assert_eq!(refusal("shell.signedInAs", ["user"]), takes_a_name);
    assert_eq!(refusal("shell.signedInAs", ["names"]), takes_a_name);
    assert_eq!(refusal("shell.signedInAs", ["name", "user"]), takes_a_name);
    let twice = refusal("common.elapsed.hoursMinutes", ["count", "count"]);
    assert_eq!(
        twice,
        "common.elapsed.hoursMinutes takes {count} and {minutes}"
    );
    let nothing = refusal("nav.patients", ["name"]);
    assert_eq!(nothing, "nothing is filled into this text");
}

#[test]
fn a_text_with_a_number_has_the_words_and_the_digits_of_its_language() {
    let events = |language: Language, count: u32| {
        counted!(
            language,
            "admin.audit.summary.one",
            "admin.audit.summary.other",
            count
        )
    };
    assert_eq!(
        [0, 1, 4].map(|count| events(En, count)),
        ["0 events", "1 event", "4 events"]
    );
    assert_eq!(
        [1, 4].map(|count| events(Es, count)),
        ["1 evento", "4 eventos"]
    );
    assert_eq!(
        [En, Es].map(|language| events(language, 12_000)),
        ["12,000 events", "12.000 eventos"]
    );
}

#[test]
fn a_text_with_a_number_takes_other_values_too() {
    let summary = counted!(
        En,
        "admin.audit.summaryBreakglass.one",
        "admin.audit.summaryBreakglass.other",
        1234_u32,
        breakglass = En.number(3),
    );
    assert_eq!(summary, "1,234 events, 3 breakglass");
}

#[test]
fn several_things_are_joined_the_way_the_language_does_it() {
    let list = |language: Language, items: &[&str]| language.list(items);
    let none: [&str; 0] = [];
    assert_eq!(En.list(&none), "");
    assert_eq!(list(En, &["a"]), "a");
    assert_eq!(list(En, &["a", "b"]), "a and b");
    assert_eq!(list(En, &["a", "b", "c", "d"]), "a, b, c, and d");
    assert_eq!(list(Es, &["a", "b"]), "a y b");
    assert_eq!(list(Es, &["a", "b", "c", "d"]), "a, b, c y d");
}

/// "Padre y hijo" is as wrong in Spanish as "a apple" is in English.
#[test]
fn the_spanish_and_changes_before_the_sound_of_an_i() {
    for word in ["imagen", "Iglesia", "hijo", "Hidalgo", "hi"] {
        assert_eq!(Es.list(&["a", word]), format!("a e {word}"));
        assert_eq!(En.list(&["a", word]), format!("a and {word}"));
    }
    for word in ["hielo", "Hiato", "yeso", "h", "", "a"] {
        assert_eq!(Es.list(&["a", word]), format!("a y {word}"));
    }
}

#[test]
fn the_words_somebody_searches_for_are_separated_by_commas() {
    let words = |text| search_words(text).collect::<Vec<_>>();
    assert_eq!(
        words("card on file, text to pay"),
        ["card on file", "text to pay"]
    );
    // A command with an empty word would match whatever somebody types.
    assert_eq!(words("filter, active users, ,"), ["filter", "active users"]);
    assert!(words(" , , ").is_empty() && words("").is_empty());
}
