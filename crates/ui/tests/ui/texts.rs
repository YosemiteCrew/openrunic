//! What somebody typed, and what this library says by itself.

use crate::support::{Shown, attributes, shown};
use maud::{Html, html};
use openrunic_ui::{
    Alert, AlertTone, Badge, Button, Card, Checkbox, Choice, Column, Control, Description,
    DescriptionList, Drawer, EmptyState, Footer, FooterColumn, Glyph, Icon, IconButton, Input,
    Link, Logo, Modal, NavBar, Press, Progress, Radio, Select, SideNav, SideNavItem, StatusTone,
    Switch, Symbol, Tab, Table, Tabs, Tag, Textarea, Toast, ToastTone, Tooltip, VitalStat,
};

/// Every component, with the same text wherever it takes one.
fn everything(text: &str) -> Vec<(&'static str, Shown)> {
    let more = || html! { (text) };
    let submit = Press::SubmitAs {
        name: text,
        value: text,
    };
    let control = Some(Control {
        label: text,
        press: Press::Open(text),
    });
    let links = &[Link {
        label: text,
        href: text,
    }];
    let alert = Alert {
        title: text,
        message: text,
        body: Some(more()),
        action: Some(more()),
        close: text,
        id: text,
        class: text,
        ..Alert::new(AlertTone::Info, text)
    };
    let button = Button {
        label: text,
        name: text,
        press: submit,
        form: text,
        busy: text,
        needs: text,
        controls: text,
        described_by: text,
        id: text,
        ..Button::default()
    };
    let commands = Button {
        label: text,
        press: Press::Commands(text),
        ..Button::default()
    };
    let card = Card {
        title: text,
        overline: text,
        body: more(),
        footer: Some(more()),
        id: text,
        class: text,
        ..Card::default()
    };
    let checkbox = Checkbox {
        label: text,
        hint: text,
        error: text,
        name: text,
        value: text,
        id: text,
        ..Checkbox::default()
    };
    let hidden = Checkbox {
        label: text,
        label_hidden: true,
        id: text,
        ..Checkbox::default()
    };
    let descriptions = DescriptionList {
        items: &[Description {
            term: text,
            value: more(),
            ..Description::default()
        }],
        caption: text,
    };
    let drawer = Drawer {
        title: text,
        description: Some(more()),
        meta: Some(more()),
        body: more(),
        footer: Some(more()),
        close: control,
        id: text,
        ..Drawer::default()
    };
    let empty = EmptyState {
        title: text,
        message: text,
        action: Some(more()),
        ..EmptyState::default()
    };
    let footer = Footer {
        columns: &[FooterColumn { title: text, links }],
        note: text,
        sibling_note: Some(more()),
    };
    let icon_button = IconButton {
        press: submit,
        form: text,
        described_by: text,
        id: text,
        ..IconButton::new(Icon::X, text)
    };
    let input = Input {
        label: text,
        name: text,
        id: text,
        value: text,
        placeholder: text,
        hint: text,
        suffix: text,
        autocomplete: text,
        options: text,
        class: text,
        ..Input::default()
    };
    let modal = Modal {
        title: text,
        description: text,
        body: Some(more()),
        footer: Some(more()),
        close: control,
        id: text,
        ..Modal::default()
    };
    let nav_bar = NavBar {
        links,
        active: text,
        home: text,
        home_label: text,
        label: text,
        menu_label: text,
        actions: Some(more()),
        id: text,
        ..NavBar::default()
    };
    let radio = Radio {
        label: text,
        hint: text,
        name: text,
        value: text,
        id: text,
        ..Radio::default()
    };
    let select = Select {
        label: text,
        name: text,
        id: text,
        options: vec![Choice::new(text, text)],
        value: text,
        error: text,
        class: text,
        ..Select::default()
    };
    let side_nav = SideNav {
        items: &[SideNavItem::new(Icon::Calendar, text, text)],
        active: text,
        label: text,
        menu_label: text,
        close_label: text,
        footer: Some(more()),
        id: text,
        class: text,
    };
    let switch = Switch {
        label: text,
        hint: text,
        name: text,
        value: text,
        id: text,
        part: text,
        ..Switch::default()
    };
    let symbol = Symbol {
        label: text,
        class: text,
        ..Symbol::new(Icon::Check)
    };
    let table = Table {
        rows: &[()],
        columns: &[Column {
            header: text,
            cell: &|()| more(),
            ..Column::default()
        }],
        caption: text,
        row_id: &|()| text.to_owned(),
        id: text,
    };
    let tabs = Tabs {
        label: text,
        tabs: &[Tab {
            id: text,
            label: text,
            href: text,
            hint: text,
            ..Tab::default()
        }],
        panel: more(),
        id: text,
        ..Tabs::default()
    };
    let tag = Tag {
        label: text,
        remove: control,
        class: text,
        ..Tag::default()
    };
    let textarea = Textarea {
        label: text,
        name: text,
        id: text,
        value: text,
        placeholder: text,
        hint: text,
        max_length: Some(1000),
        ..Textarea::default()
    };
    let toast = Toast {
        title: text,
        message: text,
        action: Some(more()),
        close: text,
        id: text,
        ..Toast::new(ToastTone::Info, text)
    };
    let tooltip = Tooltip {
        id: text,
        label: text,
        trigger: more(),
        ..Tooltip::default()
    };
    let vital_stat = VitalStat {
        label: text,
        value: more(),
        unit: text,
        state: StatusTone::Success,
        state_label: text,
        captured_at: text,
        ..VitalStat::default()
    };
    let glyph = Glyph {
        loading: text,
        ..Glyph::default()
    };
    let badge = Badge {
        label: text,
        ..Badge::default()
    };
    vec![
        ("Alert", shown(alert)),
        ("Badge", shown(badge)),
        ("Button", shown(button)),
        ("Button", shown(commands)),
        ("Card", shown(card)),
        ("Checkbox", shown(checkbox)),
        ("Checkbox", shown(hidden)),
        ("DescriptionList", shown(descriptions)),
        ("Drawer", shown(drawer)),
        ("EmptyState", shown(empty)),
        ("Footer", shown(footer)),
        ("Glyph", shown(glyph)),
        ("IconButton", shown(icon_button)),
        ("Input", shown(input)),
        ("Logo", shown(Logo::default())),
        ("Modal", shown(modal)),
        ("NavBar", shown(nav_bar)),
        ("Progress", shown(Progress::new(text))),
        ("Radio", shown(radio)),
        ("Select", shown(select)),
        ("SideNav", shown(side_nav)),
        ("Switch", shown(switch)),
        ("Symbol", shown(symbol)),
        ("Table", shown(table)),
        ("Tabs", shown(tabs)),
        ("Tag", shown(tag)),
        ("Textarea", shown(textarea)),
        ("Toast", shown(toast)),
        ("Tooltip", shown(tooltip)),
        ("VitalStat", shown(vital_stat)),
    ]
}

/// The elements of a component and the names of their attributes, without what is in them.
fn built(component: &Shown) -> Vec<String> {
    let elements = component.all("*");
    let elements = elements.iter();
    elements
        .map(|one| format!("{} {:?}", one.value().name(), attributes(one)))
        .collect()
}

/// How often the text is said, as a text or in an attribute.
fn said(component: &Shown, text: &str) -> usize {
    let texts = component.texts(":root");
    let in_texts = texts.iter().map(|all| all.matches(text).count());
    let elements = component.all("*");
    let values = elements.iter().flat_map(|one| one.value().attrs());
    let in_values = values.map(|(_, value)| value.matches(text).count());
    in_texts.sum::<usize>() + in_values.sum::<usize>()
}

#[test]
fn whatever_somebody_types_stays_a_text() {
    let harmless = everything("Okafor");
    for text in [
        "<script>alert(1)</script>",
        "\"><img src=x onerror=alert(1)>",
        "' autofocus onfocus='alert(1)",
        "</textarea></title></style><b>",
        "&lt;b&gt; &amp;amp; &#60;",
    ] {
        for ((name, usual), (_, typed)) in harmless.iter().zip(everything(text)) {
            assert_eq!(built(usual), built(&typed), "{name} with {text}");
            // And it is all there, letter for letter.
            let (wanted, found) = (said(usual, "Okafor"), said(&typed, text));
            assert_eq!(wanted, found, "{name} with {text}");
        }
    }
}

#[test]
fn no_component_says_a_word_that_it_was_not_given() {
    for (name, component) in everything("") {
        for text in component.texts(":root") {
            assert!(!text.contains(char::is_alphabetic), "{name}: {text}");
        }
        for element in component.all("*") {
            for attribute in [
                "aria-label",
                "alt",
                "title",
                "placeholder",
                "aria-valuetext",
            ] {
                let said = element.attr(attribute).unwrap_or_default();
                // The name of the project is the same in every language.
                assert!(["", "openrunic"].contains(&said), "{name}: {said}");
            }
        }
    }
}

#[test]
fn a_drawing_of_a_page_goes_in_as_it_is() {
    // Whatever is a drawing already is not written out a second time as text.
    let badge = html! { (Badge { label: "Active", ..Badge::default() }) };
    let card = shown(Card {
        heading: Some(badge.clone()),
        body: badge.clone(),
        footer: Some(badge),
        ..Card::default()
    });
    assert_eq!(card.all(".or-badge").len(), 3);
    assert_eq!(card.texts(".or-badge"), ["Active"; 3]);
    let nothing: Html = Html::default();
    assert!(!shown(nothing).has("body *"));
}
