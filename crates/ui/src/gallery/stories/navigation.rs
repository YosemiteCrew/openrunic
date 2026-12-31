//! [`Footer`], [`NavBar`], [`SideNav`] and [`Tabs`].

use super::{Component, Ground, Room, Story};
use maud::{Html, html};
use openrunic_ui::{
    BandTone, Button, ButtonVariant, Footer, FooterColumn, Icon, Link, NavBar, SideNav,
    SideNavItem, Size, Tab, Tabs,
};

pub fn components() -> Vec<Component> {
    vec![footer(), nav_bar(), side_nav(), tabs()]
}

const fn link<'a>(label: &'a str, href: &'a str) -> Link<'a> {
    Link { label, href }
}

fn footer() -> Component {
    const COLUMNS: &[FooterColumn<'_>] = &[
        FooterColumn {
            title: "Product",
            links: &[
                link("Records", "#records"),
                link("Results", "#results"),
                link("Care team", "#care-team"),
                link("Consent", "#consent"),
            ],
        },
        FooterColumn {
            title: "Open source",
            links: &[
                link("GitHub", "#github"),
                link("Licence", "#licence"),
                link("Roadmap", "#roadmap"),
                link("Security", "#security"),
            ],
        },
        FooterColumn {
            title: "Docs",
            links: &[
                link("Quick start", "#quick-start"),
                link("FHIR R4 mapping", "#fhir-r4-mapping"),
                link("Self-hosting", "#self-hosting"),
                link("API reference", "#api-reference"),
            ],
        },
    ];
    const FEWER: &[FooterColumn<'_>] = &[
        FooterColumn {
            title: "Docs",
            links: &[
                link("Quick start", "#quick-start"),
                link("FHIR R4 mapping", "#fhir-r4-mapping"),
            ],
        },
        FooterColumn {
            title: "Open source",
            links: &[link("GitHub", "#github"), link("Licence", "#licence")],
        },
    ];
    let usual = Footer {
        columns: COLUMNS,
        note: "The open-source operating system for human health.",
        sibling_note: None,
    };
    let with_sibling = Footer {
        sibling_note: Some(html! {
            "AGPL-3.0 - Sibling project: Yosemite Crew, for animal health."
        }),
        ..usual.clone()
    };
    let compact = Footer {
        columns: FEWER,
        note: "Self-hosted or managed. No telemetry by default.",
        sibling_note: Some(html! { "AGPL-3.0 - Every clinical rule is published." }),
    };
    let on_espresso = |name, about, footer: &Footer<'_>| Story {
        ground: Ground::Espresso,
        room: Room::All,
        ..Story::new(name, about, html! { (footer) })
    };
    Component {
        group: "Navigation",
        name: "Footer",
        about: "The dark band at the end of a public page.",
        stories: vec![
            on_espresso("Default", "", &usual),
            on_espresso(
                "With sibling note",
                "The one place where the sibling project may be named, beside openrunic and never as \
                 one mark with it.",
                &with_sibling,
            ),
            on_espresso("Compact", "", &compact),
            on_espresso(
                "Lockup only",
                "For a page that has its links in the text.",
                &Footer {
                    columns: &[],
                    ..usual.clone()
                },
            ),
            Story {
                room: Room::Phone,
                ..on_espresso(
                    "Responsive",
                    "One column below the other, and 44 pixels for every link.",
                    &with_sibling,
                )
            },
        ],
    }
}

fn nav_bar() -> Component {
    const SECTIONS: &[Link<'_>] = &[
        link("Product", "#product"),
        link("Docs", "#docs"),
        link("Open source", "#open-source"),
        link("Blog", "#blog"),
    ];
    let small = |label, variant| Button {
        label,
        variant,
        size: Size::Small,
        ..Button::default()
    };
    let start = |variant| Some(html! { (small("Get started", variant)) });
    let bar = NavBar {
        links: SECTIONS,
        active: "#docs",
        home: "#product",
        home_label: "openrunic home",
        label: "Sections",
        menu_label: "Menu",
        actions: start(ButtonVariant::Primary),
        ..NavBar::default()
    };
    let two_buttons = html! {
        (small("Star on GitHub", ButtonVariant::Ghost))
        (Button {
            icon_after: Some(Icon::ArrowRight),
            ..small("Read the docs", ButtonVariant::Primary)
        })
    };
    let across = |name, about, bar: &NavBar<'_>| Story {
        room: Room::All,
        ..Story::new(name, about, html! { (bar) })
    };
    let on_a_page = html! {
        div class="gallery-screen" {
            (bar)
            div class="gallery-article" {
                p class="or-overline gallery-quiet" { "FHIR R4" }
                h1 class="or-h1" { "Observations" }
                p class="or-body-lg gallery-width-620 gallery-quiet" {
                    "Every reading is stored as an Observation resource. Blood glucose for Testina \
                     Patientsson, MRN OR-100482, reads 7.4 mmol/L - Above range on 12 August 2026."
                }
                p class="or-mono" { "Observation/8867-4" }
            }
        }
    };
    let phone = html! {
        div class="gallery-screen" {
            (bar)
            div class="gallery-stack gallery-gap-3 gallery-page" {
                h1 class="or-h2" { "Records" }
                p class="or-small gallery-quiet" {
                    "Open the menu to move between sections. Nothing here depends on hover."
                }
            }
        }
    };
    Component {
        group: "Navigation",
        name: "NavBar",
        about: "The bar at the top of a public page.",
        stories: vec![
            across("Default", "", &bar),
            Story {
                ground: Ground::Espresso,
                ..across(
                    "Espresso",
                    "For a dark band: bone ink and an inverse button.",
                    &NavBar {
                        tone: BandTone::Espresso,
                        actions: start(ButtonVariant::Inverse),
                        ..bar.clone()
                    },
                )
            },
            across(
                "Active section",
                "A heavier weight and a rule below the word, and not only another colour.",
                &NavBar {
                    active: "#open-source",
                    ..bar.clone()
                },
            ),
            across(
                "Custom actions",
                "",
                &NavBar {
                    actions: Some(two_buttons),
                    ..bar.clone()
                },
            ),
            across(
                "Lockup only",
                "Without an address the logo is a picture.",
                &NavBar {
                    links: &[],
                    home: "",
                    ..bar.clone()
                },
            ),
            Story {
                room: Room::All,
                ..Story::new("On a page", "", on_a_page)
            },
            Story::responsive(
                "Below 768 pixels the sections wait behind a button, which the browser opens by itself.",
                phone,
            ),
        ],
    }
}

fn side_nav() -> Component {
    let area = SideNavItem::new;
    let counted = |count, item| SideNavItem { count, ..item };
    let today = area(Icon::Sun, "Today", "#today");
    let records = counted(128, area(Icon::FolderOpen, "Records", "#records"));
    let results = counted(4, area(Icon::FlaskConical, "Results", "#results"));
    let care_team = area(Icon::Users, "Care team", "#care-team");
    let items = [
        today,
        records,
        results,
        care_team,
        area(Icon::ShieldCheck, "Consent", "#consent"),
        area(Icon::Settings, "Settings", "#settings"),
    ];
    let with_messages = [
        today,
        records,
        results,
        counted(12, area(Icon::Mail, "Messages", "#messages")),
        care_team,
    ];
    let account = html! {
        div class="gallery-account" {
            span class="gallery-initials" aria-hidden="true" { "TP" }
            span {
                b class="or-caption" { "Testina Patientsson" }
                span class="or-caption gallery-quiet" { "MRN OR-100482" }
            }
        }
    };
    let nav = |items, active, footer| {
        html! {
            (SideNav {
                items,
                active,
                label: "Primary",
                menu_label: "Menu",
                close_label: "Close",
                footer,
                ..SideNav::default()
            })
        }
    };
    let shell = |nav: Html| {
        html! {
            div class="gallery-shell" {
                (nav)
                div class="gallery-stack gallery-gap-3 gallery-shell__main" {
                    h1 class="or-h2" { "Records" }
                    p class="or-small gallery-quiet" {
                        "128 records for Testina Patientsson, MRN OR-100482. Last sync 12 Aug 2026."
                    }
                }
            }
        }
    };
    let on_a_page = |name, about, nav| Story {
        room: Room::All,
        ..Story::new(name, about, shell(nav))
    };
    let phone = html! {
        div class="gallery-shell gallery-shell--phone" {
            div class="gallery-page--narrow" { (nav(&items, "#records", Some(account.clone()))) }
            div class="gallery-stack gallery-gap-3 gallery-shell__main" {
                h1 class="or-h3" { "Results" }
                p class="or-body" { "7.4 mmol/L - Above range" }
                p class="or-mono" { "Observation/8867-4" }
                (Button {
                    label: "Export NDJSON",
                    size: Size::Small,
                    variant: ButtonVariant::Secondary,
                    icon: Some(Icon::Download),
                    ..Button::default()
                })
            }
        }
    };
    Component {
        group: "Navigation",
        name: "SideNav",
        about: "The areas of the app.",
        stories: vec![
            on_a_page("Default", "", nav(&items, "#records", None)),
            on_a_page(
                "Active row",
                "Cream paper, a terracotta icon and a heavier weight.",
                nav(&items, "#care-team", None),
            ),
            on_a_page(
                "With counts",
                "The digits stand below each other.",
                nav(&with_messages, "#results", None),
            ),
            on_a_page(
                "With footer",
                "It stays at the lower end.",
                nav(&items, "#today", Some(account)),
            ),
            Story::responsive(
                "Below 1024 pixels it waits behind a button, which the browser opens by itself.",
                phone,
            ),
        ],
    }
}

/// A section: its id, its label, and what stands in it.
type Section = (&'static str, &'static str, &'static str, &'static str);

fn tabs() -> Component {
    const SUMMARY: Section = (
        "summary",
        "Summary",
        "Testina Patientsson",
        "MRN OR-100482. Born 4 March 1978. Last seen 12 Aug 2026 by Dr. Amara Okafor.",
    );
    const RESULTS: Section = (
        "results",
        "Results",
        "Glucose",
        "7.4 mmol/L, above the 4.0 to 5.9 reference range. Collected fasting on 12 Aug 2026.",
    );
    const MEDICATIONS: Section = (
        "medications",
        "Medications",
        "Metformin 500 mg",
        "Twice daily with food. Started 3 Feb 2026, no end date.",
    );
    fn tab(id: &'static str, label: &'static str) -> Tab<'static> {
        Tab {
            id,
            label,
            href: "#section",
            ..Tab::default()
        }
    }
    fn strip(tabs: &[Tab<'_>], (selected, _, heading, text): Section) -> Html {
        html! {
            (Tabs {
                label: "Record sections",
                tabs,
                selected,
                panel: html! {
                    div class="gallery-stack gallery-gap-2 gallery-text" {
                        h3 class="or-h3" { (heading) }
                        p class="or-body" { (text) }
                    }
                },
                ..Tabs::default()
            })
        }
    }
    let usual = [
        tab(SUMMARY.0, SUMMARY.1),
        tab(RESULTS.0, RESULTS.1),
        tab(MEDICATIONS.0, MEDICATIONS.1),
        tab("notes", "Notes"),
    ];
    let icons = [Icon::User, Icon::FlaskConical, Icon::Pill, Icon::FileText];
    let with_icons: Vec<_> = usual
        .iter()
        .zip(icons)
        .map(|(tab, icon)| Tab {
            icon: Some(icon),
            ..*tab
        })
        .collect();
    let with_hints: Vec<_> = usual
        .iter()
        .zip(["", "4", "2", "12"])
        .map(|(tab, hint)| Tab { hint, ..*tab })
        .collect();
    let imaging = Tab {
        disabled: true,
        ..tab("imaging", "Imaging")
    };
    let mut with_disabled = usual.to_vec();
    with_disabled.insert(2, imaging);
    let more = [
        tab("allergies", "Allergies"),
        tab("immunisations", "Immunisations"),
        tab("care-team", "Care team"),
        tab("documents", "Documents"),
        tab("consent", "Consent"),
    ];
    let controlled = html! {
        div class="gallery-stack" {
            (strip(&usual, MEDICATIONS))
            p class="or-caption gallery-quiet" { "Open section: medications" }
        }
    };
    let phone = html! {
        div class="gallery-stack gallery-page" {
            p class="or-small gallery-quiet" { "Record for Testina Patientsson, MRN OR-100482." }
            (strip(&usual, RESULTS))
        }
    };
    Component {
        group: "Navigation",
        name: "Tabs",
        about: "The sections of one thing, of which one is open.",
        stories: vec![
            Story::new(
                "Default",
                "Every tab is a link to the page with that section.",
                strip(&usual, SUMMARY),
            ),
            Story::new("With icons", "", strip(&with_icons, RESULTS)),
            Story::new(
                "With hints",
                "How much is in a section.",
                strip(&with_hints, RESULTS),
            ),
            Story::new(
                "With disabled tab",
                "Paler, in the same colours, and the arrow keys pass over it.",
                strip(&with_disabled, SUMMARY),
            ),
            Story::new("Controlled", "The page says which one is open.", controlled),
            Story::new(
                "Overflow",
                "The row scrolls sideways, because two rows of tabs do not read as one.",
                strip(&[usual.as_slice(), &more].concat(), SUMMARY),
            ),
            Story::responsive("44 pixels high, and the row scrolls under a thumb.", phone),
        ],
    }
}
