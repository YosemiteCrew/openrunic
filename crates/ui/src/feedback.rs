//! What is going on: [`Alert`], [`Toast`], [`EmptyState`], [`Progress`] and [`Tooltip`].

use crate::actions::Size;
use crate::icon::Icon;
use crate::markup::{given, words};
use maud::{Html, Output, ToHtml, html_lazy};

words! {
    /// What an [`Alert`] is about.
    AlertTone {
        /// Something is worth knowing, and nothing is wrong.
        #[default]
        Info "info",
        /// Look closely before relying on this.
        Caution "caution",
        /// Something went wrong or is out of range. A screen reader stops what it is saying for this
        /// one and waits for a pause with the others, so keep it for what cannot wait.
        Danger "danger",
        /// Something is done and stays done.
        Success "success",
    }
}

/// A notice that stands in the page for as long as what it says is true.
///
/// State the fact in the title and the next step in the message. Colour and icon say how serious it is
/// to somebody who sees them, and `tone_label` says it to everybody else.
///
/// The control that closes it is hidden until the browser program has loaded, because without it
/// nothing would happen. The program then takes the notice away without asking the server.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Alert, AlertTone, Button, ButtonVariant, Press, Size};
/// html! {
///     (Alert {
///         title: "Unverified source",
///         message: "This record came from an outside clinic. Check the source before you rely on it.",
///         action: Some(html! {
///             (Button {
///                 label: "View the source",
///                 variant: ButtonVariant::Ghost,
///                 size: Size::Small,
///                 press: Press::Open("/documents/12"),
///                 ..Button::default()
///             })
///         }),
///         ..Alert::new(AlertTone::Caution, "Caution")
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Debug)]
pub struct Alert<'a> {
    /// How serious it is.
    pub tone: AlertTone,
    /// The same in a word, such as `Caution`. Only a screen reader says it, before the title.
    pub tone_label: &'a str,
    /// The fact, in one line.
    pub title: &'a str,
    /// The next step, or what is behind the fact.
    pub message: &'a str,
    /// More than a sentence, after the message.
    pub body: Option<Html>,
    /// One quiet, small [`Button`](crate::Button) for the step that the message names.
    pub action: Option<Html>,
    /// An icon that fits better than the one of the tone.
    pub icon: Option<Icon>,
    /// What the control is called that takes it away, such as `Dismiss`. Without a name there is no
    /// such control, which is right as long as the fact still stands.
    pub close: &'a str,
    /// Its id.
    pub id: &'a str,
    /// A class of the page, for its place.
    pub class: &'a str,
}

impl<'a> Alert<'a> {
    /// A notice of this tone. The word for the tone has no default, because nobody who sees the page
    /// would notice that it is missing.
    pub fn new(tone: AlertTone, tone_label: &'a str) -> Self {
        Self {
            tone,
            tone_label,
            title: "",
            message: "",
            body: None,
            action: None,
            icon: None,
            close: "",
            id: "",
            class: "",
        }
    }
}

impl ToHtml for Alert<'_> {
    fn append_html_to(&self, output: &mut Output) {
        // Danger has the octagon here and not the triangle, because the triangle is what caution
        // looks like everywhere.
        let icon = self.icon.unwrap_or(match self.tone {
            AlertTone::Info => Icon::Info,
            AlertTone::Caution => Icon::TriangleAlert,
            AlertTone::Danger => Icon::OctagonAlert,
            AlertTone::Success => Icon::Check,
        });
        output.push(html_lazy! {
            div class={
                "or-alert or-alert--" (self.tone.word())
                @if !self.class.is_empty() { " " (self.class) }
            }
                id=[given(self.id)]
                role=(if self.tone == AlertTone::Danger { "alert" } else { "status" }) {
                (icon.drawn(18, "or-alert__icon"))
                span class="or-alert__tone" { (self.tone_label) }
                div class="or-alert__body" {
                    @if let Some(title) = given(self.title) {
                        span class="or-alert__title" { (title) }
                    }
                    @if let Some(message) = given(self.message) {
                        span class="or-alert__message" { (message) }
                    }
                    @if let Some(body) = &self.body { (body) }
                    @if let Some(action) = &self.action { (action) }
                }
                @if let Some(label) = given(self.close) { (dismissal("or-alert__close", label)) }
            }
        });
    }
}

/// The control that takes a message away. It is hidden until the program is there that does it.
fn dismissal(class: &str, label: &str) -> impl ToHtml {
    html_lazy! {
        button type="button" class=(class) aria-label=(label) data-dismiss hidden {
            (Icon::X.drawn(16, ""))
        }
    }
}

words! {
    /// What a [`Toast`] confirms.
    ToastTone {
        /// Something has started, or is worth knowing.
        #[default]
        Info "info",
        /// It worked.
        Success "success",
        /// It did not work. A screen reader stops what it is saying for this one.
        Danger "danger",
    }
}

/// A confirmation that passes by, on espresso, for what somebody has just done. What has to stay on the
/// page is an [`Alert`].
///
/// It only draws itself. Where it stands, and that there are never more than three, is up to the page.
/// With `dismiss_after` the browser program takes it away by itself, though not while somebody points
/// at it or has the focus in it.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Toast, ToastTone};
/// html! {
///     (Toast {
///         title: "Record shared",
///         message: "Dr. Okafor can now view your 2026 labs.",
///         close: "Dismiss",
///         dismiss_after: Some(6),
///         ..Toast::new(ToastTone::Success, "Success")
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Debug)]
pub struct Toast<'a> {
    /// What it confirms.
    pub tone: ToastTone,
    /// The same in a word, such as `Success`. Only a screen reader says it, before the title.
    pub tone_label: &'a str,
    /// The fact, in one line.
    pub title: &'a str,
    /// The next step, or what is behind the fact.
    pub message: &'a str,
    /// One small [`Button`](crate::Button), quiet or inverse, for the step that the message names.
    pub action: Option<Html>,
    /// What the control is called that takes it away, such as `Dismiss`. Without a name there is none.
    pub close: &'a str,
    /// After how many seconds it goes by itself. Leave it out when there is something to press in it.
    pub dismiss_after: Option<u32>,
    /// Its id.
    pub id: &'a str,
}

impl<'a> Toast<'a> {
    /// A confirmation of this tone, which stays until somebody closes it.
    pub fn new(tone: ToastTone, tone_label: &'a str) -> Self {
        Self {
            tone,
            tone_label,
            title: "",
            message: "",
            action: None,
            close: "",
            dismiss_after: None,
            id: "",
        }
    }
}

impl ToHtml for Toast<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let icon = match self.tone {
            ToastTone::Info => Icon::Info,
            ToastTone::Success => Icon::Check,
            ToastTone::Danger => Icon::TriangleAlert,
        };
        output.push(html_lazy! {
            div class={ "or-toast or-toast--" (self.tone.word()) } id=[given(self.id)]
                role=(if self.tone == ToastTone::Danger { "alert" } else { "status" })
                data-dismiss-after=[self.dismiss_after] {
                (icon.drawn(18, "or-toast__icon"))
                span class="or-toast__tone" { (self.tone_label) }
                div class="or-toast__body" {
                    @if let Some(title) = given(self.title) {
                        span class="or-toast__title" { (title) }
                    }
                    @if let Some(message) = given(self.message) {
                        span class="or-toast__message" { (message) }
                    }
                    @if let Some(action) = &self.action { (action) }
                }
                @if let Some(label) = given(self.close) { (dismissal("or-toast__close", label)) }
            }
        });
    }
}

/// What stands where there is nothing yet: no records, no results, no one who has access.
///
/// First the fact, then the next step, in the calm voice: no jokes and no exclamation mark. The picture
/// above says nothing, so a screen reader passes over it.
///
/// The fact is a heading of the second level. It stands right below the title of the page on most
/// screens, and no level may be left out there.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Button, EmptyState, Icon, Press};
/// html! {
///     (EmptyState {
///         icon: Some(Icon::Search),
///         title: "No records match \"glucose 2024\"",
///         message: "Try a wider date range, or search by code.",
///         action: Some(html! {
///             (Button { label: "Clear filters", press: Press::Open("/records"), ..Button::default() })
///         }),
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Debug, Default)]
pub struct EmptyState<'a> {
    /// The fact, in one line.
    pub title: &'a str,
    /// The next step.
    pub message: &'a str,
    /// The one [`Button`](crate::Button) that takes it.
    pub action: Option<Html>,
    /// What kind of thing there is none of. Without an icon it shows the mark of openrunic.
    pub icon: Option<Icon>,
}

impl ToHtml for EmptyState<'_> {
    fn append_html_to(&self, output: &mut Output) {
        output.push(html_lazy! {
            div class="or-empty-state" {
                @match self.icon {
                    Some(icon) => (icon.drawn(32, "or-empty-state__icon")),
                    None => { span class="or-empty-state__glyph" aria-hidden="true" {} }
                }
                h2 class="or-h3 or-empty-state__title" { (self.title) }
                @if let Some(message) = given(self.message) {
                    p class="or-body or-empty-state__message" { (message) }
                }
                @if let Some(action) = &self.action {
                    div class="or-empty-state__action" { (action) }
                }
            }
        });
    }
}

words! {
    /// The colour of a [`Progress`] bar. It only repeats what the label says.
    ProgressTone {
        /// Under way.
        #[default]
        Accent "accent",
        /// Finished, or healthy.
        Success "success",
        /// Failing.
        Danger "danger",
    }
}

/// How far something has come: an export, an import.
///
/// Without a value nobody knows how far, and a short band travels along the track instead.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::Progress;
/// html! {
///     (Progress {
///         value: Some(1284.0),
///         max: 2000.0,
///         show_value: true,
///         ..Progress::new("Export in progress")
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Progress<'a> {
    /// What is running.
    pub label: &'a str,
    /// How far it has come, between nothing and `max`.
    pub value: Option<f64>,
    /// How much there is to do.
    pub max: f64,
    /// Whether the label and the percentage stand above the bar. Without them only a screen reader
    /// says what the bar is about, so say it next to it.
    pub show_value: bool,
    /// Its colour.
    pub tone: ProgressTone,
    /// How thick it is.
    pub size: Size,
}

impl<'a> Progress<'a> {
    const WHOLE: f64 = 100.0;

    /// A bar for something that has started, counted up to a hundred.
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            value: None,
            max: Self::WHOLE,
            show_value: false,
            tone: ProgressTone::default(),
            size: Size::default(),
        }
    }
}

impl ToHtml for Progress<'_> {
    fn append_html_to(&self, output: &mut Output) {
        // Nothing can be measured against nothing, so a scale that is none counts to a hundred.
        let whole = if self.max.is_finite() && self.max > 0.0 {
            self.max
        } else {
            Self::WHOLE
        };
        let done = self
            .value
            .filter(|value| value.is_finite())
            .map(|value| if value > 0.0 { value.min(whole) } else { 0.0 });
        let percent = done.map(|done| format!("{}%", (done / whole * 100.0).round()));
        output.push(html_lazy! {
            div class={
                "or-progress or-progress--" (self.tone.word()) " or-progress--" (self.size.word())
                @if done.is_none() { " or-progress--indeterminate" }
            } {
                @if self.show_value {
                    div class="or-progress__header" {
                        span class="or-progress__label" { (self.label) }
                        @if let Some(percent) = &percent {
                            span class="or-progress__value" { (percent) }
                        }
                    }
                }
                div class="or-progress__track" role="progressbar" aria-label=(self.label)
                    aria-valuemin="0" aria-valuemax=(whole)
                    aria-valuenow=[done] aria-valuetext=[percent.as_deref()] {
                    svg class="or-progress__fill" width=[percent.as_deref()] {}
                }
            }
        });
    }
}

words! {
    /// On which side of what it explains a [`Tooltip`] opens.
    Side {
        /// Above it.
        #[default]
        Top "top",
        /// Below it.
        Bottom "bottom",
        /// Left of it.
        Left "left",
        /// Right of it.
        Right "right",
    }
}

/// A few words more about something, while somebody points at it or has the focus on it.
///
/// It is never the only place where something stands: nobody points with a finger, and an enlarged
/// screen may not show it. What it explains has to take the focus, and names the tooltip in its
/// `described_by`, so that a screen reader says the words whether they are visible or not.
///
/// The browser opens and closes it by itself. The browser program adds that Escape closes it.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Icon, IconButton, Press, Side, Tooltip};
/// html! {
///     (Tooltip {
///         id: "export-format",
///         label: "One record per line, as NDJSON",
///         side: Side::Bottom,
///         trigger: html! {
///             (IconButton {
///                 press: Press::Download("/exports/12"),
///                 described_by: "export-format",
///                 ..IconButton::new(Icon::Download, "Export")
///             })
///         },
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Debug, Default)]
pub struct Tooltip<'a> {
    /// The id that what it explains has in its `described_by`.
    pub id: &'a str,
    /// The words. A whole sentence belongs into the page.
    pub label: &'a str,
    /// Where it opens.
    pub side: Side,
    /// What it explains.
    pub trigger: Html,
}

impl ToHtml for Tooltip<'_> {
    fn append_html_to(&self, output: &mut Output) {
        output.push(html_lazy! {
            span class="or-tooltip" {
                (self.trigger)
                span class={ "or-tooltip__bubble or-tooltip__bubble--" (self.side.word()) }
                    id=[given(self.id)] role="tooltip" { (self.label) }
            }
        });
    }
}
