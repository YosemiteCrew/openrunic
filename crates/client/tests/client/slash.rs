use openrunic_client::slash::{Command, answers, command, insert};

fn found(text: &str) -> Option<Command> {
    command(text, text.encode_utf16().count())
}

fn typed(typed: &str, start: usize) -> Option<Command> {
    Some(Command {
        typed: typed.to_owned(),
        start,
    })
}

#[test]
fn a_slash_at_the_beginning_of_a_word_starts_a_command() {
    assert_eq!(found("/"), typed("", 0));
    assert_eq!(found("/vit"), typed("vit", 0));
    assert_eq!(found("Reviewed /vit"), typed("vit", 9));
    assert_eq!(found("Reviewed\n/follow-up"), typed("follow-up", 9));
    assert_eq!(found("/hba1c"), typed("hba1c", 0));
}

#[test]
fn a_slash_inside_a_word_or_a_date_does_not() {
    for text in [
        "his/her",
        "12/05",
        "and/or",
        "120/80",
        "//",
        "/vitals done",
        "/vit!",
        "",
        "vit",
    ] {
        assert_eq!(found(text), None, "{text}");
    }
}

#[test]
fn only_what_stands_in_front_of_the_caret_counts() {
    assert_eq!(command("/vitals", 4), typed("vit", 0));
    assert_eq!(command("a /vitals", 1), None);
}

#[test]
fn a_command_is_found_behind_characters_of_every_length_and_in_every_script() {
    assert_eq!(found("🩺 /Größe"), typed("Größe", 3));
    assert_eq!(found("/दवा"), typed("दवा", 0));
}

#[test]
fn an_entry_answers_by_its_name_or_its_label() {
    assert!(answers("vitals", "Record vital signs", ""));
    assert!(answers("vitals", "Record vital signs", "vit"));
    assert!(answers("vitals", "Record vital signs", "SIGNS"));
    assert!(!answers("vitals", "Record vital signs", "plan"));
}

#[test]
fn the_text_takes_the_place_of_the_command_and_the_caret_stands_behind_it() {
    assert_eq!(
        insert("Seen today /vit and well", 11, 15, "BP 120/80"),
        ("Seen today BP 120/80 and well".to_owned(), 20)
    );
}

#[test]
fn a_space_is_added_only_where_one_is_missing() {
    assert_eq!(insert("", 0, 0, "Plan"), ("Plan".to_owned(), 4));
    assert_eq!(insert("Well", 4, 4, "Plan"), ("Well Plan".to_owned(), 9));
    assert_eq!(insert("Well\n", 5, 5, "Plan"), ("Well\nPlan".to_owned(), 9));
    assert_eq!(insert("Well ", 5, 5, "Plan"), ("Well Plan".to_owned(), 9));
}

#[test]
fn a_caret_that_went_back_behind_the_slash_loses_nothing() {
    assert_eq!(
        insert("Well /vit", 5, 2, "BP"),
        ("Well BP/vit".to_owned(), 7)
    );
}
