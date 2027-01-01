//! What the stylesheet has to say, because no markup can.
//!
//! How things look is a matter for the eye. These are the rules whose loss would not show on a picture
//! of a component, or not on the picture that somebody happens to look at.

use openrunic_ui::stylesheet;
use std::collections::BTreeSet;

/// What the stylesheet says about its selectors.
struct Rule {
    /// The conditions around it, such as `@media (min-width: 768px)`.
    conditions: Vec<String>,
    selectors: Vec<String>,
    /// What it says: a property and its value.
    says: Vec<(String, String)>,
}

fn rules() -> Vec<Rule> {
    let styles = String::from_utf8(stylesheet("").bytes.into_owned()).unwrap();
    let mut rules = Vec::new();
    let mut conditions = Vec::new();
    let mut rest = &*styles;
    while let Some(at) = rest.find(['{', '}']) {
        let (before, after) = rest.split_at(at);
        let before = before.split_whitespace().collect::<Vec<_>>().join(" ");
        rest = &after[1..];
        if after.starts_with('}') {
            conditions.pop();
        } else if before.starts_with('@') && before != "@font-face" {
            conditions.push(before);
        } else {
            let (inside, after) = rest.split_once('}').unwrap();
            rest = after;
            let says = inside.split(';').filter_map(|one| one.split_once(':'));
            let says = says.map(|(name, value)| {
                let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
                (name.trim().to_owned(), value)
            });
            rules.push(Rule {
                conditions: conditions.clone(),
                selectors: before.split(", ").map(str::to_owned).collect(),
                says: says.collect(),
            });
        }
    }
    assert!(rules.len() > 400 && conditions.is_empty());
    rules
}

/// Every value that this selector gets for a property, with the conditions in which it does.
fn values(selector: &str, property: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for rule in rules() {
        if rule.selectors.iter().any(|one| one == selector) {
            let says = rule.says.into_iter().filter(|(name, _)| name == property);
            found.extend(says.map(|(_, value)| (value, rule.conditions.join(" "))));
        }
    }
    found
}

/// The one value that a selector has for a property, on every screen and in every state.
fn always(selector: &str, property: &str) -> String {
    match &values(selector, property)[..] {
        [(value, condition)] if condition.is_empty() => value.clone(),
        other => panic!("{selector} has for {property}: {other:?}"),
    }
}

#[test]
fn what_is_hidden_stays_hidden_whatever_its_class_says() {
    assert_eq!(always("[hidden]", "display"), "none !important");
}

#[test]
fn a_long_title_breaks_instead_of_running_out_of_its_frame() {
    for selector in [".or-card__title", ".or-description-list__pair > *"] {
        assert_eq!(always(selector, "overflow-wrap"), "anywhere");
    }
}

#[test]
fn a_wide_table_scrolls_in_its_own_frame() {
    assert_eq!(always(".or-table__scroll", "overflow-x"), "auto");
    // What is there for a screen reader only is placed absolutely. Without this it would be placed on
    // the page and make the page itself wider.
    assert_eq!(always(".or-table__scroll", "position"), "relative");
    // The shade at the edge stays, and the paper that covers it goes along with the last column.
    let background = always(".or-table__scroll", "background");
    let paper_over_shade = "no-repeat local, linear-gradient";
    assert!(background.contains(paper_over_shade), "{background}");
    assert!(background.ends_with("no-repeat scroll"), "{background}");
}

#[test]
fn a_row_keeps_its_first_cell_in_view_on_every_screen() {
    // However wide the window is, the place of the table may be narrower than the table.
    for selector in [".or-table__th:first-child", ".or-table__td:first-child"] {
        assert_eq!(always(selector, "position"), "sticky");
        assert_eq!(always(selector, "left"), "0");
    }
}

#[test]
fn a_name_takes_half_of_a_narrow_table_at_most_and_wraps_there() {
    let only_there = |value: &str| [(value.to_owned(), "@container (width < 480px)".to_owned())];
    let (name, words) = (".or-table__name", ".or-table__name > div");
    assert_eq!(values(name, "white-space"), only_there("normal"));
    let half = "fit-content(calc(50cqw - 2 * var(--space-4)))";
    assert_eq!(values(name, "grid-template-columns"), only_there(half));
    // Without a width of its own the box would be as narrow as its longest word, because the table scrolls.
    assert_eq!(values(name, "width"), only_there("max-content"));
    // A word that needs more than half gets it, and one that never ends does not.
    let most = "max(9rem, 50cqw - 2 * var(--space-4))";
    assert_eq!(values(words, "max-width"), only_there(most));
    assert_eq!(values(words, "overflow-wrap"), only_there("break-word"));
    // A hyphen that is not part of a code would be read as one, so only the heading gets it.
    assert!(values(words, "hyphens").is_empty());
    let heading = ".or-table__th > .or-table__name > div";
    assert_eq!(values(heading, "hyphens"), only_there("auto"));
    assert_eq!(values(heading, "overflow-wrap"), only_there("anywhere"));
}

#[test]
fn a_box_without_words_beside_it_stands_in_the_middle_of_its_row() {
    // What aligns it with the first line of its label would push it down there, by half its height on a
    // phone.
    let alone = ".or-checkbox:has(> .or-checkbox__box:last-child)";
    let top = "--or-checkbox-box-top";
    assert_eq!(always(alone, top), "0px");
    assert_eq!(
        always(".or-checkbox__box", "margin-top"),
        format!("var({top})")
    );
    // And what somebody presses goes along with it.
    let press = values(".or-checkbox__input", "top");
    assert_eq!(press.len(), 2);
    assert!(press.iter().all(|(value, _)| value.contains(top)));
}

#[test]
fn a_click_goes_through_what_is_only_drawn_over_a_control() {
    for selector in [
        ".or-checkbox__box",
        ".or-radio__box",
        ".or-select__chevron",
        ".or-tooltip__bubble",
    ] {
        assert_eq!(always(selector, "pointer-events"), "none", "{selector}");
    }
}

#[test]
fn a_tooltip_opens_for_the_pointer_and_for_the_keyboard() {
    // It is hidden and not gone, or a screen reader could not say it.
    assert_eq!(always(".or-tooltip__bubble", "visibility"), "hidden");
    assert!(values(".or-tooltip__bubble", "display").is_empty());
    for opener in [":hover", ":focus-within"] {
        let bubble = format!(".or-tooltip{opener} > .or-tooltip__bubble:not([data-closed])");
        assert_eq!(always(&bubble, "visibility"), "visible");
    }
}

#[test]
fn a_drawer_that_the_browser_has_closed_is_gone_with_its_scrim() {
    let closed = ".or-drawer:not(:has(dialog[open]))";
    assert_eq!(always(closed, "display"), "none");
}

#[test]
fn a_drawer_scrolls_as_a_whole_where_the_screen_is_low() {
    // Its buttons could not be reached otherwise.
    let low = |value: &str| (value.to_owned(), "@media (max-height: 480px)".to_owned());
    assert_eq!(values(".or-drawer__panel", "overflow-y"), [low("auto")]);
    let body = values(".or-drawer__body", "overflow-y");
    assert_eq!(body.last(), Some(&low("visible")));
    let body = values(".or-drawer__body", "flex");
    assert_eq!(body.last(), Some(&low("1 0 auto")));
}

#[test]
fn a_drawer_that_is_open_is_printed_whole_and_without_the_page_behind_it() {
    let on_paper = |value: &str| (value.to_owned(), "@media print".to_owned());
    let everything_else = "body:has(.or-drawer__panel[open]) \
                           :not(:has(.or-drawer__panel)):not(.or-drawer__panel):not(.or-drawer__panel *)";
    assert_eq!(values(everything_else, "display"), [on_paper("none")]);
    assert_eq!(
        values(".or-drawer__panel", "max-height").last(),
        Some(&on_paper("none"))
    );
    assert_eq!(
        values(".or-drawer__body", "overflow"),
        [on_paper("visible")]
    );
    assert_eq!(
        values(".or-drawer__footer", "display").last(),
        Some(&on_paper("none"))
    );
}

#[test]
fn a_table_on_paper_wraps_its_words_because_nobody_can_scroll_there() {
    let on_paper = |value: &str| (value.to_owned(), "@media print".to_owned());
    for cell in [".or-table__th", ".or-table__td"] {
        assert_eq!(
            values(cell, "white-space").last(),
            Some(&on_paper("normal")),
            "{cell}"
        );
    }
}

#[test]
fn a_menu_that_is_open_when_the_window_gets_wide_does_not_fall_out_of_the_bar() {
    let wide = "@media (min-width: 768px)";
    let place = |selector| values(selector, "position");
    assert_eq!(
        place(".or-nav-bar__panel"),
        [("absolute".into(), String::new())]
    );
    let shut = place(".or-nav-bar__panel:not(:popover-open)");
    assert_eq!(shut, [("static".into(), wide.into())]);
}

#[test]
fn a_menu_button_shows_a_cross_while_its_menu_is_open() {
    let shut = ".or-nav-bar:not(:has(:popover-open)) .or-nav-bar__toggle > :last-child";
    let open = ".or-nav-bar:has(:popover-open) .or-nav-bar__toggle > :first-child";
    assert_eq!(always(shut, "display"), "none");
    assert_eq!(always(open, "display"), "none");
}

#[test]
fn what_is_only_a_background_is_drawn_where_the_system_sets_the_colours() {
    // Otherwise nobody sees there whether something is on, or which one is chosen.
    let forced = |value: &str| {
        (
            value.to_owned(),
            "@media (forced-colors: active)".to_owned(),
        )
    };
    for selector in [
        ".or-switch__control::before",
        ".or-radio__dot",
        ".or-side-nav__logo",
        ".or-nav-bar__logo",
        ".or-footer__logo",
    ] {
        let last = values(selector, "background").pop();
        assert_eq!(last, Some(forced("canvastext")), "{selector}");
    }
    let edge = values(".or-switch__control", "border").pop();
    assert_eq!(edge, Some(forced("1px solid canvastext")));
}

#[test]
fn the_page_behind_a_question_stands_still() {
    let page = ":root:has(.or-modal dialog[open])";
    assert_eq!(always(page, "overflow"), "hidden");
}

#[test]
fn what_moves_stands_still_for_whoever_asked_for_that() {
    let still = "@media (prefers-reduced-motion: reduce)".to_owned();
    for property in ["animation-duration", "transition-duration"] {
        let wanted = ("0.01ms !important".to_owned(), still.clone());
        assert_eq!(values("*", property), [wanted]);
    }
    // At the end of these two there would be nothing left to see.
    for (selector, property, value) in [
        (".or-glyph--animate .or-glyph__track", "opacity", "1"),
        (
            ".or-progress--indeterminate .or-progress__fill",
            "transform",
            "none",
        ),
    ] {
        let last = values(selector, property).pop();
        assert_eq!(last, Some((value.to_owned(), still.clone())), "{selector}");
    }
}

#[test]
fn every_colour_is_one_of_the_tokens() {
    for rule in rules() {
        if rule.selectors == [":root"] {
            continue;
        }
        for (property, value) in rule.says {
            let words: Vec<_> = value
                .split(|c: char| !(c.is_ascii_alphanumeric() || "#-_\"'.".contains(c)))
                .collect();
            let is_a_colour = |word: &&str| {
                let number = word.strip_prefix('#');
                number.is_some_and(|digits| digits.chars().all(|c| c.is_ascii_hexdigit()))
                    || ["rgb", "rgba", "hsl", "hsla", "hwb", "lab", "lch", "oklch"].contains(word)
                    || ["white", "black", "gray", "grey", "red", "green", "blue"].contains(word)
            };
            let colour = words.iter().find(|word| is_a_colour(word));
            assert_eq!(colour, None, "{:?} {property}", rule.selectors);
        }
    }
}

#[test]
fn every_token_that_a_rule_names_is_there() {
    let rules = rules();
    let says = || rules.iter().flat_map(|rule| &rule.says);
    let tokens: BTreeSet<_> = says()
        .filter(|(name, _)| name.starts_with("--"))
        .map(|(name, _)| &**name)
        .collect();
    let mut named = 0;
    for (property, value) in says() {
        for part in value.split("var(").skip(1) {
            let token = part.split(')').next().unwrap();
            // One with a comma says itself what counts when it is not there.
            if !token.contains(',') {
                assert!(tokens.contains(token), "{property}: {value}");
                named += 1;
            }
        }
    }
    assert!(named > 700);
}

#[test]
fn terracotta_never_says_how_something_is() {
    let states = [
        "success", "danger", "error", "caution", "info", "neutral", "warning", "status", "state",
    ];
    let mut found = 0;
    for rule in rules() {
        let about = rule.selectors.join(" ");
        if !states
            .iter()
            .any(|state| about.contains(&format!("-{state}")))
        {
            continue;
        }
        found += 1;
        for (property, value) in rule.says {
            let is_for_actions = ["terracotta", "action-primary", "action-accent"]
                .iter()
                .any(|colour| value.contains(colour));
            assert!(!is_for_actions, "{about} {{ {property}: {value} }}");
        }
    }
    assert!(found > 20, "{found}");
}
