//! The marks of openrunic: [`Logo`] and [`Glyph`].

use crate::files::{FOLDER, served};
use crate::markup::given;
use maud::{Output, ToHtml, html_lazy};

/// The name of the product, which is the same in every language. It is the only text that a component
/// writes by itself; every other one comes from the page.
pub(crate) const BRAND: &str = "openrunic";

/// Which build of the logo.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LogoVariant {
    /// The mark and the name next to each other, for headers. At least 120 pixels wide.
    #[default]
    Horizontal,
    /// The mark above the name, for a closing card. At least 80 pixels wide.
    Stacked,
    /// The mark alone. At least 16 pixels wide.
    Glyph,
}

/// Which colours the logo has.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LogoTheme {
    /// The colour of the text around it. The stacked logo has no such build and shows the light one.
    #[default]
    Ink,
    /// Espresso on a bone panel.
    Light,
    /// Bone on an espresso panel.
    Dark,
}

/// The logo. Use it wherever the name appears as a mark, and never set the name in a font instead.
///
/// The drawings are files as they were approved: never redrawn, never turned, and without gradient,
/// shadow or outline. Leave half the height of the mark free around it. The mark alone may be
/// terracotta, the name never is.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Logo, LogoTheme, LogoVariant};
/// html! {
///     (Logo::default())
///     (Logo { variant: LogoVariant::Stacked, theme: LogoTheme::Dark, height: 120 })
/// }
/// # ;
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Logo {
    /// Which build.
    pub variant: LogoVariant,
    /// Which colours.
    pub theme: LogoTheme,
    /// How many pixels high. The width follows.
    pub height: u32,
}

impl Default for Logo {
    fn default() -> Self {
        Self {
            variant: LogoVariant::default(),
            theme: LogoTheme::default(),
            height: 32,
        }
    }
}

impl ToHtml for Logo {
    fn append_html_to(&self, output: &mut Output) {
        let (ink, light, dark, (wide, high)) = match self.variant {
            LogoVariant::Horizontal => (
                Some("or-logo--mask"),
                "lockup-horizontal-light.svg",
                "lockup-horizontal-dark.svg",
                (480, 132),
            ),
            LogoVariant::Stacked => (
                None,
                "lockup-stacked-light.svg",
                "lockup-stacked-dark.svg",
                (320, 280),
            ),
            LogoVariant::Glyph => (
                Some("or-logo--mask or-logo--glyph"),
                "glyph-espresso.svg",
                "glyph-bone.svg",
                (1, 1),
            ),
        };
        let width = (self.height * wide + high / 2) / high;
        let image = if self.theme == LogoTheme::Dark {
            dark
        } else {
            light
        };
        output.push(html_lazy! {
            @match ink.filter(|_| self.theme == LogoTheme::Ink) {
                Some(mask) => {
                    svg class={ "or-logo " (mask) } role="img" aria-label=(BRAND)
                        width=(width) height=(self.height) {}
                }
                None => {
                    img class="or-logo or-logo--image" alt=(BRAND)
                        src=[served(image).map(|name| format!("{FOLDER}{name}"))]
                        width=(width) height=(self.height);
                }
            }
        });
    }
}

/// The mark alone: large and quiet where there is nothing to show yet, or while something loads.
///
/// It takes the colour of the text around it, and terracotta is allowed. While something loads the six
/// strokes come up one after another; somebody who has asked their device for less movement sees the
/// whole mark stand still.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::Glyph;
/// html! {
///     (Glyph { size: 96, ..Glyph::default() })
///     (Glyph { loading: "Loading the schedule", ..Glyph::default() })
/// }
/// # ;
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Glyph<'a> {
    /// How many pixels wide and high, at least 16.
    pub size: u32,
    /// What is being loaded, for somebody who cannot see the strokes. With it the mark moves; without
    /// it the mark stands still and is called openrunic.
    pub loading: &'a str,
}

impl Default for Glyph<'_> {
    fn default() -> Self {
        Self {
            size: 48,
            loading: "",
        }
    }
}

impl ToHtml for Glyph<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let loading = given(self.loading);
        output.push(html_lazy! {
            span .or-glyph .or-glyph--animate[loading.is_some()]
                role="img" aria-label=(loading.unwrap_or(BRAND)) {
                svg class="or-glyph__track" width=(self.size) height=(self.size) {}
                @if loading.is_some() {
                    @for _ in 0..6 { span class="or-glyph__stroke" {} }
                }
            }
        });
    }
}
