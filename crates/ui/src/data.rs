//! What is known: [`Table`], [`DescriptionList`], [`VitalStat`], [`Badge`] and [`Tag`].

use crate::actions::{Control, Pressable};
use crate::icon::Icon;
use crate::markup::{given, words};
use maud::{Html, Output, ToHtml, html, html_lazy};

words! {
    /// What a [`Badge`] says about something.
    BadgeTone {
        /// Good to know: waiting, invited, closed.
        #[default]
        Neutral "neutral",
        /// As it should be: in range, active, paid.
        Success "success",
        /// Not as it should be: out of range, overdue, refused.
        Danger "danger",
        /// New or special. No status: that is what the three above are for.
        Accent "accent",
        /// For an espresso band, or something that is not about health at all.
        Ink "ink",
    }
}

/// How something is going, in a word: a result, a claim, an appointment.
///
/// The word carries the meaning, and icon and colour only repeat it, so it still reads in a black and
/// white print and for somebody who cannot tell olive from red. A [`Tag`] says what something is; a
/// badge says how it is going.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Badge, BadgeTone, Icon};
/// html! {
///     (Badge { label: "Above range", tone: BadgeTone::Danger, ..Badge::default() })
///     (Badge { label: "Sample received", icon: Some(Icon::FlaskConical), ..Badge::default() })
/// }
/// # ;
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct Badge<'a> {
    /// The word.
    pub label: &'a str,
    /// What kind of word it is.
    pub tone: BadgeTone,
    /// An icon that fits better than the one of the tone.
    pub icon: Option<Icon>,
    /// Whether it does without any icon.
    pub text_only: bool,
}

impl ToHtml for Badge<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let icon = self.icon.unwrap_or(match self.tone {
            BadgeTone::Neutral => Icon::Info,
            BadgeTone::Success => Icon::Check,
            BadgeTone::Danger => Icon::TriangleAlert,
            BadgeTone::Accent => Icon::Sparkle,
            BadgeTone::Ink => Icon::Circle,
        });
        output.push(html_lazy! {
            span class={ "or-badge or-badge--" (self.tone.word()) } {
                @if !self.text_only { (icon.drawn(13, "or-badge__icon")) }
                (self.label)
            }
        });
    }
}

/// What something is: a filter that is set, a category, a code. It has no colour, because it says
/// nothing about how it is going; a [`Badge`] does that.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Control, Press, Tag};
/// html! {
///     (Tag { label: "Observation/8867-4", mono: true, ..Tag::default() })
///     (Tag {
///         label: "Cardiology",
///         remove: Some(Control { label: "Remove Cardiology", press: Press::Open("/patients") }),
///         ..Tag::default()
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct Tag<'a> {
    /// What it says.
    pub label: &'a str,
    /// Whether that is a code, in which every character counts.
    pub mono: bool,
    /// Takes it away again, for a filter. Name the filter in its label: in a row of five, "Remove"
    /// alone says nothing.
    pub remove: Option<Control<'a>>,
    /// A class of the page, for its place.
    pub class: &'a str,
}

impl ToHtml for Tag<'_> {
    fn append_html_to(&self, output: &mut Output) {
        output.push(html_lazy! {
            span class={
                "or-tag"
                @if self.mono { " or-tag--mono" }
                @if self.remove.is_some() { " or-tag--removable" }
                @if !self.class.is_empty() { " " (self.class) }
            } {
                (self.label)
                @if let Some(remove) = self.remove {
                    (Pressable {
                        name: remove.label,
                        press: remove.press,
                        ..Pressable::new("or-tag__remove", Icon::X.drawn(12, "or-tag__remove-icon"))
                    })
                }
            }
        });
    }
}

words! {
    /// On which side the text of a column stands.
    Align {
        /// Where reading starts.
        #[default]
        Left "left",
        /// In the middle, for an icon or a check box.
        Center "center",
        /// Under each other by their last digit.
        Right "right",
    }
}

/// A column of a [`Table`]: its heading, and what stands in it for each row.
///
/// The two are one thing here, so that no value can end up under the heading of another.
pub struct Column<'a, T> {
    /// What the column is called.
    pub header: &'a str,
    /// What stands in it for a row.
    pub cell: &'a dyn Fn(&T) -> Html,
    /// On which side. Without a choice a numeric column stands on the right and any other on the left.
    pub align: Option<Align>,
    /// Whether it holds codes, in which every character counts.
    pub mono: bool,
    /// Whether it holds measurements or money, which are compared down the column.
    pub numeric: bool,
}

impl<T> Default for Column<'_, T> {
    fn default() -> Self {
        Self {
            header: "",
            cell: &|_| Html::default(),
            align: None,
            mono: false,
            numeric: false,
        }
    }
}

/// Many records, one below the other. For a single one use a [`DescriptionList`].
///
/// A table that is wider than its place scrolls sideways inside its own frame, and its first column
/// stays where it is, so that a value never loses the thing it is about. The frame can be reached with
/// the keyboard, because somebody without a mouse could not scroll it otherwise.
///
/// Write `rows` first: the compiler then knows what a row is when it comes to the columns.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Badge, Column, Table};
/// # struct Reading { id: u32, taken: &'static str, value: &'static str }
/// # let readings = [Reading { id: 1, taken: "12 Aug 2026", value: "118" }];
/// html! {
///     (Table {
///         rows: &readings,
///         caption: "Systolic pressure, last four readings",
///         columns: &[
///             Column { header: "Taken", cell: &|reading| html! { (reading.taken) }, ..Column::default() },
///             Column {
///                 header: "Systolic",
///                 numeric: true,
///                 cell: &|reading| html! { (reading.value) },
///                 ..Column::default()
///             },
///         ],
///         row_id: &|reading| format!("reading-{}", reading.id),
///         ..Table::default()
///     })
/// }
/// # ;
/// ```
pub struct Table<'a, T> {
    /// The records.
    pub rows: &'a [T],
    /// The columns, from left to right.
    pub columns: &'a [Column<'a, T>],
    /// What the table shows, in a sentence above it. It is also what a screen reader calls the frame.
    pub caption: &'a str,
    /// The id of a row. With one the browser program knows a row again when the list has changed.
    pub row_id: &'a dyn Fn(&T) -> String,
    /// The id of the whole table.
    pub id: &'a str,
}

impl<T> Default for Table<'_, T> {
    fn default() -> Self {
        Self {
            rows: &[],
            columns: &[],
            caption: "",
            row_id: &|_| String::new(),
            id: "",
        }
    }
}

impl<T> ToHtml for Table<'_, T> {
    fn append_html_to(&self, output: &mut Output) {
        let caption = given(self.caption);
        output.push(html_lazy! {
            div class="or-table" id=[given(self.id)] {
                div class="or-table__scroll" tabindex="0"
                    role=[caption.map(|_| "region")] aria-label=[caption] {
                    table class="or-table__grid" {
                        @if let Some(caption) = caption {
                            caption class="or-table__caption" { (caption) }
                        }
                        thead {
                            tr {
                                @for (number, column) in self.columns.iter().enumerate() {
                                    th scope="col" class={ "or-table__th" (column.side()) } {
                                        (boxed(number, column.header))
                                    }
                                }
                            }
                        }
                        tbody {
                            @for row in self.rows {
                                tr class="or-table__row" id=[given(&(self.row_id)(row))] {
                                    @for (number, column) in self.columns.iter().enumerate() {
                                        td class={
                                            "or-table__td" (column.side())
                                            @if column.mono { " or-table__cell--mono" }
                                            @if column.numeric { " or-table__cell--numeric" }
                                        } {
                                            (boxed(number, (column.cell)(row)))
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        });
    }
}

/// What stands in the first column has a box, which leaves room beside it in a narrow table.
fn boxed(number: usize, what: impl ToHtml) -> Html {
    html! {
        @if number == 0 { div class="or-table__name" { div { (what) } } } @else { (what) }
    }
}

impl<T> Column<'_, T> {
    fn side(&self) -> impl ToHtml {
        let own = if self.numeric {
            Align::Right
        } else {
            Align::Left
        };
        let align = self.align.unwrap_or(own);
        html_lazy! { " or-table__cell--" (align.word()) }
    }
}

/// One line of a [`DescriptionList`].
#[derive(Clone, Debug, Default)]
pub struct Description<'a> {
    /// What is known, such as `Date of birth`.
    pub term: &'a str,
    /// What it is.
    pub value: Html,
    /// Whether the value is a code, in which every character counts.
    pub mono: bool,
    /// Whether the value is a measurement or an amount.
    pub numeric: bool,
}

/// What is known about one thing: a patient, a document, a consent. For many use a [`Table`].
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Description, DescriptionList};
/// html! {
///     (DescriptionList {
///         caption: "Patient",
///         items: &[
///             Description { term: "Name", value: html! { "Testina Patientsson" }, ..Description::default() },
///             Description { term: "MRN", value: html! { "OR-100482" }, mono: true, ..Description::default() },
///         ],
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct DescriptionList<'a> {
    /// The lines, in the order in which they are read.
    pub items: &'a [Description<'a>],
    /// What the list is about. It stands above the list and names it.
    pub caption: &'a str,
}

impl ToHtml for DescriptionList<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let caption = given(self.caption);
        output.push(html_lazy! {
            @if let Some(caption) = caption {
                p class="or-description-list__caption" { (caption) }
            }
            dl class="or-description-list" aria-label=[caption] {
                @for item in self.items {
                    div class="or-description-list__pair" {
                        dt class="or-description-list__term" { (item.term) }
                        dd class={
                            "or-description-list__value"
                            @if item.mono { " or-description-list__value--mono" }
                            @if item.numeric { " or-description-list__value--numeric" }
                        } { (item.value) }
                    }
                }
            }
        });
    }
}

words! {
    /// Where a measurement lies.
    StatusTone {
        /// Good to know, neither good nor bad.
        #[default]
        Neutral "neutral",
        /// In range.
        Success "success",
        /// Out of range.
        Danger "danger",
    }
}

/// One number that matters, large: a vital sign, a balance, how many claims were denied.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Icon, StatusTone, VitalStat};
/// html! {
///     (VitalStat {
///         label: "Heart rate",
///         icon: Some(Icon::HeartPulse),
///         value: html! { "88" },
///         unit: "bpm",
///         state: StatusTone::Success,
///         state_label: "In range",
///         captured_at: "Today, 07:12",
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Debug, Default)]
pub struct VitalStat<'a> {
    /// What is measured.
    pub label: &'a str,
    /// The icon before the label.
    pub icon: Option<Icon>,
    /// The number.
    pub value: Html,
    /// What it is counted in.
    pub unit: &'a str,
    /// Where it lies. It only colours the words of `state_label`; without them it does not show.
    pub state: StatusTone,
    /// Where it lies, in words.
    pub state_label: &'a str,
    /// When it was measured.
    pub captured_at: &'a str,
}

impl ToHtml for VitalStat<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let state_icon = match self.state {
            StatusTone::Neutral => Icon::Minus,
            StatusTone::Success => Icon::Check,
            StatusTone::Danger => Icon::TriangleAlert,
        };
        output.push(html_lazy! {
            div class={ "or-vital-stat or-vital-stat--" (self.state.word()) } {
                span class="or-vital-stat__label" {
                    @if let Some(icon) = self.icon { (icon.drawn(14, "or-vital-stat__label-icon")) }
                    (self.label)
                }
                span class="or-vital-stat__reading" {
                    span class="or-vital-stat__value" { (self.value) }
                    @if let Some(unit) = given(self.unit) {
                        span class="or-vital-stat__unit" { (unit) }
                    }
                }
                @if let Some(words) = given(self.state_label) {
                    span class="or-vital-stat__state" {
                        (state_icon.drawn(13, "or-vital-stat__state-icon"))
                        (words)
                    }
                }
                @if let Some(when) = given(self.captured_at) {
                    span class="or-vital-stat__captured" { (when) }
                }
            }
        });
    }
}
