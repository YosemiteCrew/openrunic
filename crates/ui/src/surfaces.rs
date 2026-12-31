//! What things stand on: [`Card`], [`Modal`] and [`Drawer`].

use crate::actions::{Control, IconButton, Size};
use crate::icon::Icon;
use crate::markup::{given, words};
use maud::{Html, Output, ToHtml, html_lazy};

words! {
    /// The paper of a [`Card`]. Depth comes from the paper first: bone is the page, cream lies on it,
    /// and white is for fields and tables.
    CardTone {
        /// The usual card.
        #[default]
        Cream "cream",
        /// The page itself, with a hairline around it, for something quieter.
        Bone "bone",
        /// For figures, tables and fields.
        White "white",
        /// Espresso. Everything in it that takes its colours from the tokens follows by itself.
        Inverse "inverse",
    }
}

/// The level of a heading. It says where something stands in the outline of a page, and not how large
/// it is written.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HeadingLevel {
    /// A part of the page, whose own heading is the only first level.
    #[default]
    H2,
    /// A part of a part.
    H3,
    /// One level further down.
    H4,
    /// One level further down.
    H5,
    /// The lowest there is.
    H6,
}

/// A part of the page that belongs together, with a heading that also names it for a screen reader.
///
/// Do not put boxes into boxes: the one card that may lie in another is a white one with a table or
/// fields. A card that is raised throws a shadow; one per screen may.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Card, HeadingLevel};
/// html! {
///     (Card {
///         overline: "Vitals",
///         title: "Blood pressure",
///         level: HeadingLevel::H3,
///         body: html! { p class="or-body" { "118 / 74 mmHg, in range." } },
///         ..Card::default()
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Debug, Default)]
pub struct Card<'a> {
    /// What it is about.
    pub title: &'a str,
    /// What its heading shows instead, where that is more than text. Give the title as well, because a
    /// screen reader calls the card by it.
    pub heading: Option<Html>,
    /// Where the heading stands in the outline.
    pub level: HeadingLevel,
    /// A word above the title that says what kind of thing it is.
    pub overline: &'a str,
    /// Its name for a screen reader, when it has no title.
    pub label: &'a str,
    /// Its paper.
    pub tone: CardTone,
    /// Whether it throws a shadow.
    pub raised: bool,
    /// What is in it.
    pub body: Html,
    /// What stands at its end, below a hairline.
    pub footer: Option<Html>,
    /// Its id.
    pub id: &'a str,
    /// A class of the page, for its place or its content.
    pub class: &'a str,
}

impl ToHtml for Card<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let class = "or-h3 or-card__title";
        let title = html_lazy! {
            @if let Some(heading) = &self.heading { (heading) } @else { (self.title) }
        };
        output.push(html_lazy! {
            section id=[given(self.id)]
                class={
                    "or-card or-card--" (self.tone.word())
                    @if self.raised { " or-card--raised" }
                    @if !self.class.is_empty() { " " (self.class) }
                }
                aria-label=[given(self.title).or(given(self.label))] {
                @if let Some(overline) = given(self.overline) {
                    p class="or-overline or-card__overline" { (overline) }
                }
                @if !self.title.is_empty() || self.heading.is_some() {
                    @match self.level {
                        HeadingLevel::H2 => h2 class=(class) { (title) },
                        HeadingLevel::H3 => h3 class=(class) { (title) },
                        HeadingLevel::H4 => h4 class=(class) { (title) },
                        HeadingLevel::H5 => h5 class=(class) { (title) },
                        HeadingLevel::H6 => h6 class=(class) { (title) },
                    }
                }
                (self.body)
                @if let Some(footer) = &self.footer { div class="or-card__footer" { (footer) } }
            }
        });
    }
}

words! {
    /// How wide a [`Modal`] gets. On a phone it always fills the screen.
    ModalWidth {
        /// 460 pixels, for a question.
        #[default]
        Question "question",
        /// 520 pixels, for a question with something to look at or to tick.
        Decision "decision",
        /// 560 pixels, for a form.
        Form "form",
        /// 720 pixels, for something to read.
        Reading "reading",
    }
}

/// A question that has to be answered before anything else: every step that cannot be undone, and a
/// short form.
///
/// The server draws it into the page when it is open, on the address or in the answer that opens it.
/// `close` leads to the same page without it, and Escape does what `close` does. Without `close` there
/// is no way around the question. A click beside it does nothing, so that nobody loses a form by
/// accident.
///
/// The browser program puts the focus on whatever has `autofocus` in it, or else on the dialog, so that
/// title and description are said. It keeps the focus inside, makes the page behind it unreachable, and
/// afterwards puts the focus back where it was. Until it has loaded, the keyboard starts at the top of the
/// page as ever, and Escape does nothing. The stylesheet keeps the page behind it from scrolling.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Button, ButtonVariant, Control, Modal, Press};
/// html! {
///     (Modal {
///         title: "Revoke access for Dr. Amara Okafor?",
///         description: "She will lose access to your records immediately.",
///         close: Some(Control { label: "Close", press: Press::Open("/care-team") }),
///         alert: true,
///         footer: Some(html! {
///             (Button {
///                 label: "Cancel",
///                 variant: ButtonVariant::Ghost,
///                 press: Press::Open("/care-team"),
///                 ..Button::default()
///             })
///             (Button {
///                 label: "Revoke access",
///                 variant: ButtonVariant::Danger,
///                 form: "revoke",
///                 ..Button::default()
///             })
///         }),
///         ..Modal::default()
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Debug, Default)]
pub struct Modal<'a> {
    /// The question.
    pub title: &'a str,
    /// One calm line: the fact, and what happens next.
    pub description: &'a str,
    /// What there is to look at or to fill in.
    pub body: Option<Html>,
    /// The buttons, the way back first and the step itself last.
    pub footer: Option<Html>,
    /// Where the way back leads, for the control in the corner. Inside a form use
    /// [`Press::SubmitAs`](crate::Press::SubmitAs), which keeps what was typed.
    pub close: Option<Control<'a>>,
    /// Whether it warns of something. A screen reader then says all of it at once.
    pub alert: bool,
    /// How wide it gets.
    pub width: ModalWidth,
    /// Its id. A page has at most one of them open, so it is `dialog` when there is none.
    pub id: &'a str,
}

impl ToHtml for Modal<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let id = given(self.id).unwrap_or("dialog");
        let title = given(self.title);
        let description = given(self.description);
        output.push(html_lazy! {
            div class="or-modal" {
                dialog class={ "or-modal__dialog or-modal__dialog--" (self.width.word()) }
                    id=(id) open data-modal tabindex="-1" aria-modal="true"
                    role=[self.alert.then_some("alertdialog")]
                    aria-labelledby=[title.map(|_| format!("{id}-title"))]
                    aria-describedby=[description.map(|_| format!("{id}-description"))] {
                    @if title.is_some() || self.close.is_some() {
                        div class="or-modal__header" {
                            @if let Some(title) = title {
                                h2 class="or-h3 or-modal__title" id={ (id) "-title" } { (title) }
                            }
                            @if let Some(close) = self.close { (way_back(close, " or-modal__close")) }
                        }
                    }
                    @if let Some(description) = description {
                        p class="or-body or-modal__description" id={ (id) "-description" } {
                            (description)
                        }
                    }
                    @if let Some(body) = &self.body { div class="or-modal__body" { (body) } }
                    @if let Some(footer) = &self.footer { div class="or-modal__footer" { (footer) } }
                }
            }
        });
    }
}

/// The control in the corner that closes what it stands in.
fn way_back(close: Control<'_>, class: &'static str) -> impl ToHtml {
    IconButton {
        press: close.press,
        size: Size::Small,
        closes: true,
        ..IconButton::new(Icon::X, close.label)
    }
    .placed(class)
}

words! {
    /// How wide a [`Drawer`] gets. On a phone it always fills the screen.
    DrawerWidth {
        /// 480 pixels, for a form.
        #[default]
        Form "form",
        /// 640 pixels, for a form with something next to it.
        Wide "wide",
        /// 720 pixels, for a record with all that belongs to it.
        Record "record",
    }
}

/// One record out of a list, next to that list, which stays visible: a claim, a user, a facility. For a
/// question use a [`Modal`].
///
/// It is opened and closed like a modal, and a click beside it closes it as well. In a browser that knows
/// `closedby`, that click and Escape work before the program has loaded. Never open two.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Badge, Control, Drawer, DrawerWidth, Press};
/// html! {
///     (Drawer {
///         title: "Ridgeview Clinic",
///         description: Some(html! { "Where appointments and charges are booked." }),
///         meta: Some(html! { (Badge { label: "Active", ..Badge::default() }) }),
///         close: Some(Control { label: "Close", press: Press::Open("/admin/facilities") }),
///         width: DrawerWidth::Record,
///         body: html! { p { "Six rooms." } },
///         ..Drawer::default()
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Debug, Default)]
pub struct Drawer<'a> {
    /// What the record is called.
    pub title: &'a str,
    /// One line about it, such as its number and a date.
    pub description: Option<Html>,
    /// How it is going, in a [`Badge`](crate::Badge) or two.
    pub meta: Option<Html>,
    /// Everything else about it. This part scrolls, and takes the focus so that the arrow keys move it.
    pub body: Html,
    /// The buttons, the way back first and the step itself last. They stay in view, unless the screen is
    /// so low that the drawer scrolls as a whole.
    pub footer: Option<Html>,
    /// Where the way back leads: the list without it. Always give one.
    pub close: Option<Control<'a>>,
    /// How wide it gets.
    pub width: DrawerWidth,
    /// Its id, which is `drawer` when there is none.
    pub id: &'a str,
}

impl ToHtml for Drawer<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let id = given(self.id).unwrap_or("drawer");
        output.push(html_lazy! {
            div class="or-drawer" {
                dialog class={ "or-drawer__panel or-drawer__panel--" (self.width.word()) }
                    id=(id) open data-modal closedby=[self.close.map(|_| "any")] tabindex="-1"
                    aria-modal="true" aria-labelledby={ (id) "-title" }
                    aria-describedby=[self.description.as_ref().map(|_| format!("{id}-description"))] {
                    div class="or-drawer__header" {
                        div class="or-drawer__heading" {
                            h2 class="or-h3" id={ (id) "-title" } { (self.title) }
                            @if let Some(description) = &self.description {
                                p class="or-small or-drawer__description" id={ (id) "-description" } {
                                    (description)
                                }
                            }
                            @if let Some(meta) = &self.meta {
                                div class="or-drawer__meta" { (meta) }
                            }
                        }
                        @if let Some(close) = self.close { (way_back(close, "")) }
                    }
                    div class="or-drawer__body" role="region" aria-labelledby={ (id) "-title" } tabindex="0" {
                        (self.body)
                    }
                    @if let Some(footer) = &self.footer {
                        div class="or-drawer__footer" { (footer) }
                    }
                }
            }
        });
    }
}
