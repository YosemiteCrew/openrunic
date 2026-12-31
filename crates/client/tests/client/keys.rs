use openrunic_client::keys::Pressed;

fn key(key: &str) -> Pressed<'_> {
    Pressed {
        key,
        ..Pressed::default()
    }
}

#[test]
fn mod_is_cmd_or_ctrl() {
    let cmd = Pressed {
        meta: true,
        ..key("k")
    };
    let ctrl = Pressed {
        ctrl: true,
        ..key("k")
    };
    assert!(cmd.is("mod+k", false));
    assert!(ctrl.is("mod+k", false));
    assert!(!key("k").is("mod+k", false));
}

#[test]
fn it_works_while_somebody_is_typing() {
    assert!(
        Pressed {
            meta: true,
            ..key("k")
        }
        .is("mod+k", true)
    );
    assert!(
        Pressed {
            alt: true,
            ..key("n")
        }
        .is("alt+n", true)
    );
    assert!(
        Pressed {
            ctrl: true,
            ..key("s")
        }
        .is("ctrl+s", true)
    );
}

#[test]
fn a_letter_alone_is_only_a_key_where_nobody_types() {
    assert!(key("/").is("/", false));
    assert!(!key("/").is("/", true));
}

#[test]
fn it_does_not_matter_how_the_letter_is_written() {
    let shifted = Pressed {
        meta: true,
        shift: true,
        ..key("K")
    };
    assert!(shifted.is("mod+k", false));
    assert!(shifted.is("Mod+K", false));
}

#[test]
fn a_key_that_needs_shift_can_ask_for_it() {
    assert!(
        !Pressed {
            ctrl: true,
            ..key("p")
        }
        .is("mod+shift+p", false)
    );
    assert!(
        Pressed {
            ctrl: true,
            shift: true,
            ..key("P")
        }
        .is("mod+shift+p", false)
    );
    assert!(
        Pressed {
            shift: true,
            ..key("?")
        }
        .is("?", false)
    );
}

#[test]
fn another_key_held_makes_it_another_key() {
    assert!(
        !Pressed {
            ctrl: true,
            alt: true,
            ..key("k")
        }
        .is("mod+k", false)
    );
    assert!(
        !Pressed {
            ctrl: true,
            ..key("/")
        }
        .is("/", false)
    );
    assert!(
        !Pressed {
            meta: true,
            ..key("/")
        }
        .is("/", false)
    );
    assert!(
        !Pressed {
            meta: true,
            ctrl: true,
            ..key("s")
        }
        .is("ctrl+s", false)
    );
    assert!(
        !Pressed {
            meta: true,
            ..key("j")
        }
        .is("mod+k", false)
    );
}

#[test]
fn a_description_without_a_key_is_never_pressed() {
    assert!(!key("").is("", false));
    assert!(
        !Pressed {
            ctrl: true,
            ..key("")
        }
        .is("ctrl+", false)
    );
}
