//! [`Glyph`], [`Logo`] and [`Symbol`].

use super::{Component, Ground, Story};
use maud::{Html, html};
use openrunic_ui::{Glyph, Icon, Logo, LogoTheme, LogoVariant, Symbol};

pub fn components() -> Vec<Component> {
    vec![glyph(), icon(), logo()]
}

fn glyph() -> Component {
    let still = |size| Glyph {
        size,
        ..Glyph::default()
    };
    let sizes = html! {
        div class="gallery-row gallery-gap-6" {
            @for size in [16, 32, 48, 96] {
                span class="gallery-stack gallery-stack--centred gallery-gap-2" {
                    (still(size))
                    span class="or-mono gallery-quiet" { (size) "px" }
                }
            }
        }
    };
    let ink = html! {
        div class="gallery-row gallery-gap-6" {
            div class="gallery-tile gallery-paper--bone" { (still(58)) }
            div class="gallery-tile gallery-paper--inverse" { (still(58)) }
            div class="gallery-tile gallery-paper--accent" { (still(58)) }
        }
    };
    let loading = html! {
        div class="gallery-stack gallery-stack--centred" {
            (Glyph { size: 56, loading: "Loading" })
            p class="or-small gallery-quiet" {
                "Loading records for Testina Patientsson, MRN OR-100482"
            }
        }
    };
    let decorative = html! {
        div class="gallery-stack gallery-stack--centred gallery-paper gallery-paper--high \
                   gallery-paper--inverse" {
            (still(96))
            h2 class="or-h3" { "No records yet" }
            p class="or-body gallery-quiet" {
                "Connect a clinic and the first bundle lands here."
            }
        }
    };
    let phone = html! {
        div class="gallery-stack gallery-stack--centred gallery-gap-3 gallery-page gallery-page--high" {
            span class="gallery-stack gallery-accent" { (still(64)) }
            h2 class="or-h3" { "Nothing to show yet" }
            p class="or-body gallery-quiet" {
                "Dr. Okafor has not shared an observation for this patient since 12 Aug 2026."
            }
        }
    };
    Component {
        group: "Brand",
        name: "Glyph",
        about: "The mark alone, still or while something loads.",
        stories: vec![
            Story::new(
                "Default",
                "A file as it was approved.",
                html! { (Glyph::default()) },
            ),
            Story::new("Sizes", "16 pixels is the smallest.", sizes),
            Story::new(
                "Ink",
                "It takes the colour of the text around it. Terracotta is allowed for the mark, and \
                 never for the name.",
                ink,
            ),
            Story::new(
                "Loading",
                "The six strokes come up one after another, 60 milliseconds apart. For somebody who has \
                 asked for less movement the mark stands still.",
                loading,
            ),
            Story::new(
                "Decorative",
                "Large on a panel it is the only decoration there is.",
                decorative,
            ),
            Story::responsive(
                "64 pixels on a phone, so that the words stay the first thing.",
                phone,
            ),
        ],
    }
}

fn icon() -> Component {
    let set = html! {
        div class="gallery-row gallery-gap-5" {
            @for icon in Icon::ALL {
                span class="gallery-stack gallery-stack--centred gallery-gap-2" {
                    (Symbol { size: 22, ..Symbol::new(*icon) })
                    span class="or-mono gallery-quiet" { (icon.name()) }
                }
            }
        }
    };
    let sizes = html! {
        div class="gallery-row gallery-gap-5" {
            @for size in [16, 20, 24, 32] {
                span class="gallery-pair" {
                    (Symbol { size, ..Symbol::new(Icon::Activity) })
                    span class="or-mono gallery-quiet" { (size) "px" }
                }
            }
        }
    };
    let ink = |class: &str, icon, words: &str| -> Html {
        html! {
            span class={ "gallery-pair" (class) } {
                (Symbol::new(icon))
                span class="or-small" { (words) }
            }
        }
    };
    let reading = |icon, label, class, words: &str| -> Html {
        html! {
            span class="gallery-pair" {
                (Symbol { label, class, ..Symbol::new(icon) })
                span class="or-body" { (words) }
            }
        }
    };
    let phone = html! {
        div class="gallery-stack gallery-page" {
            p class="or-overline gallery-quiet" { "Testina Patientsson - MRN OR-100482" }
            div class="gallery-row gallery-gap-4" {
                @for (icon, label, class) in [
                    (Icon::Check, "In range", "gallery-success"),
                    (Icon::TriangleAlert, "Above range", "gallery-danger"),
                    (Icon::Minus, "No result", "gallery-neutral"),
                ] {
                    span class="gallery-pair" {
                        (Symbol { size: 16, label, class, ..Symbol::new(icon) })
                        span class="or-small" { (label) }
                    }
                }
            }
        }
    };
    Component {
        group: "Brand",
        name: "Symbol",
        about: "An icon that stands by itself on a page.",
        stories: vec![
            Story::new(
                "Default",
                "20 pixels.",
                html! { (Symbol::new(Icon::HeartPulse)) },
            ),
            Story::new(
                "Set",
                "All there are. A name that is not among them does not compile.",
                set,
            ),
            Story::new(
                "Sizes",
                "16 pixels in a dense row, 20 beside text, 24 to 32 beside a heading.",
                sizes,
            ),
            Story::new(
                "Ink",
                "An icon has the colour of the words beside it, and those need more contrast than it does.",
                html! {
                    div class="gallery-row gallery-gap-5" {
                        (ink("", Icon::FileText, "Body ink"))
                        (ink(" gallery-quiet", Icon::Clock, "Secondary ink"))
                        (ink(" gallery-link", Icon::ShieldCheck, "Accent ink"))
                    }
                },
            ),
            Story::new(
                "Status never colour alone",
                "An icon that means something has a name, and words beside it.",
                html! {
                    div class="gallery-stack gallery-gap-3" {
                        (reading(
                            Icon::Check,
                            "In range",
                            "gallery-success",
                            "Haemoglobin A1c 5.4 percent - In range",
                        ))
                        (reading(
                            Icon::TriangleAlert,
                            "Above range",
                            "gallery-danger",
                            "Fasting glucose 7.4 mmol/L - Above range",
                        ))
                        (reading(
                            Icon::Info,
                            "Informational",
                            "gallery-neutral",
                            "Collected 12 Aug 2026 by Dr. Okafor",
                        ))
                    }
                },
            ),
            Story::responsive("Icon and word stay together when the row wraps.", phone),
        ],
    }
}

fn logo() -> Component {
    let labelled = |logo: Logo, words: Html| -> Html {
        html! {
            span class="gallery-stack gallery-stack--start gallery-gap-3" {
                (logo)
                span class="or-mono gallery-quiet" { (words) }
            }
        }
    };
    let variants = html! {
        div class="gallery-row gallery-row--low gallery-gap-7" {
            (labelled(Logo::default(), html! { "lockup-horizontal.svg" }))
            (labelled(
                Logo { variant: LogoVariant::Stacked, height: 96, ..Logo::default() },
                html! { "lockup-stacked-light.svg" },
            ))
            (labelled(
                Logo { variant: LogoVariant::Glyph, height: 40, ..Logo::default() },
                html! { "glyph.svg" },
            ))
        }
    };
    let ink = Logo {
        height: 28,
        ..Logo::default()
    };
    let themes = html! {
        div class="gallery-stack" {
            div class="gallery-panel gallery-paper--bone" { (ink) }
            div class="gallery-panel gallery-paper--inverse" { (ink) }
            div class="gallery-panel gallery-paper--accent gallery-row gallery-gap-6" {
                (Logo { variant: LogoVariant::Glyph, height: 34, ..Logo::default() })
                span class="or-small gallery-quiet" {
                    "A terracotta glyph is allowed as an accent. A terracotta wordmark never is."
                }
            }
        }
    };
    let sizes = html! {
        div class="gallery-row gallery-row--low gallery-gap-7" {
            @for height in [24, 32, 48] {
                (labelled(Logo { height, ..Logo::default() }, html! { (height) "px tall" }))
            }
        }
    };
    let on_espresso = html! {
        div class="gallery-stack gallery-stack--centred gallery-gap-5 gallery-paper \
                   gallery-paper--high gallery-paper--inverse" {
            (Logo { variant: LogoVariant::Stacked, theme: LogoTheme::Dark, height: 120 })
            p class="or-body gallery-quiet" {
                "Self-hosted health records. Every clinical rule published."
            }
        }
    };
    let phone = html! {
        header class="gallery-bar" {
            (Logo { height: 24, ..Logo::default() })
            span class="or-small gallery-quiet" { "Testina Patientsson" }
        }
    };
    Component {
        group: "Brand",
        name: "Logo",
        about: "The mark and the name.",
        stories: vec![
            Story::new(
                "Default",
                "A file as it was approved.",
                html! { (Logo::default()) },
            ),
            Story::new(
                "Variants",
                "Next to each other for headers, above each other for a closing card, and the mark alone.",
                variants,
            ),
            Story::new(
                "Themes",
                "One build takes the colour of the text around it. The light and the dark one bring theirs.",
                themes,
            ),
            Story::new(
                "Sizes",
                "At least 120 pixels wide, the stacked one 80 and the mark 16.",
                sizes,
            ),
            Story {
                ground: Ground::Espresso,
                ..Story::new("On espresso", "The dark build, with bone ink.", on_espresso)
            },
            Story::responsive(
                "24 pixels on a phone and 30 from 768, with half a glyph of free room all around.",
                phone,
            ),
        ],
    }
}
