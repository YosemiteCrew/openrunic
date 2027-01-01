//! What somebody presses: [`Button`] and [`IconButton`], and what happens then: [`Press`].

use crate::icon::Icon;
use crate::markup::{given, words};
use maud::{Html, Output, ToHtml, html_lazy};

words! {
    /// The height of a control: 32, 40 or 48 pixels, and never less than 44 on a phone.
    Size {
        /// For a row that is dense already.
        Small "sm",
        /// For everything else.
        #[default]
        Medium "md",
        /// For the one action a page is about, and for what is pressed with a finger.
        Large "lg",
    }
}

words! {
    /// How much a button weighs. A view has one primary button.
    ButtonVariant {
        /// The action the view is about, in terracotta.
        #[default]
        Primary "primary",
        /// Any other action, outlined.
        Secondary "secondary",
        /// An action that keeps quiet until somebody points at it.
        Ghost "ghost",
        /// The primary action on an espresso band.
        Inverse "inverse",
        /// Something that cannot be undone. Ask first.
        Danger "danger",
    }
}

words! {
    /// How much an [`IconButton`] weighs. There is no danger among them, because an icon alone does
    /// not say enough for something that cannot be undone.
    IconButtonVariant {
        /// The action the toolbar is about, in terracotta.
        Primary "primary",
        /// Outlined.
        Secondary "secondary",
        /// Quiet until somebody points at it.
        #[default]
        Ghost "ghost",
    }
}

/// What happens when somebody presses a button.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Press<'a> {
    /// Sends the form it stands in, or the one that its `form` names.
    #[default]
    Submit,
    /// The same, and tells the server which button it was.
    SubmitAs {
        /// The name of the field that says so, such as `step`.
        name: &'a str,
        /// What the field says, such as `confirmed`.
        value: &'a str,
    },
    /// Opens an address. The button is a link then, so it opens in a new tab as well if somebody
    /// wants that.
    Open(&'a str),
    /// Fetches the file at an address.
    Download(&'a str),
    /// Prints the page. The browser program does it, and shows the button when it has loaded.
    Print,
    /// Ends the answer that is still arriving. The browser program does it, and shows the button.
    Stop,
    /// Opens the list of commands of the text area with this id. The browser program does it, and
    /// shows the button.
    Commands(&'a str),
    /// Is a part of something that the browser program runs, such as `start` of a dictation.
    Part(&'a str),
    /// Opens the menu with this id, an element with `popover`. The browser does it by itself.
    Menu(&'a str),
    /// Closes that menu.
    CloseMenu(&'a str),
}

/// A control that a component draws itself, such as the one that closes a dialog.
#[derive(Clone, Copy, Debug)]
pub struct Control<'a> {
    /// What a screen reader calls it. The control itself only shows an icon.
    pub label: &'a str,
    /// What it does.
    pub press: Press<'a>,
}

/// The button, and the link that looks like one.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Button, ButtonVariant, Icon, Press};
/// html! {
///     (Button { label: "Sign note", icon: Some(Icon::PenLine), busy: "Signing", ..Button::default() })
///     (Button {
///         label: "All patients",
///         variant: ButtonVariant::Ghost,
///         press: Press::Open("/patients"),
///         ..Button::default()
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Debug, Default)]
pub struct Button<'a> {
    /// What stands on it: a verb, and what it is done to.
    pub label: &'a str,
    /// What stands on it instead, where that is more than text.
    pub content: Option<Html>,
    /// What a screen reader says instead, where the label alone does not say enough: "Insurance for
    /// Testina Patientsson" for one of twenty buttons that say "Insurance". Keep the words of the
    /// label in it, because somebody who speaks to their computer says what they see.
    pub name: &'a str,
    /// The icon before the label.
    pub icon: Option<Icon>,
    /// The icon after the label.
    pub icon_after: Option<Icon>,
    /// How much it weighs.
    pub variant: ButtonVariant,
    /// How high it is.
    pub size: Size,
    /// What happens when somebody presses it.
    pub press: Press<'a>,
    /// The id of the form it belongs to, when it does not stand inside that form.
    pub form: &'a str,
    /// Whether it can be pressed. Say next to it why it cannot.
    pub disabled: bool,
    /// As wide as what it stands in.
    pub full_width: bool,
    /// Whether it closes the dialog it stands in. Escape presses it then, and the form around it is
    /// sent without being checked, because somebody who goes back has not finished it.
    pub closes: bool,
    /// What it says while the form is on its way, such as `Booking`.
    pub busy: &'a str,
    /// The id of a field without which there is nothing to send, such as the one with the message. The
    /// browser program disables the button while there is nothing but spaces in that field. The server
    /// looks at what arrives all the same.
    pub needs: &'a str,
    /// Whether only a browser without the program needs it, beside a filter whose form sends itself otherwise. The
    /// browser program hides it.
    pub alone: bool,
    /// Whether what it switches is on, for a button that stands for a choice. A link cannot be pressed
    /// in, so it is marked as the current one of the choices beside it.
    pub pressed: Option<bool>,
    /// Whether what it opens is open. Say with `controls` what that is.
    pub expanded: Option<bool>,
    /// The id of what it opens or changes.
    pub controls: &'a str,
    /// The id of a text that says more about it, such as a [`Tooltip`](crate::Tooltip).
    pub described_by: &'a str,
    /// Its own id. Give one to a button that stays while its address changes.
    pub id: &'a str,
}

impl Button<'_> {
    /// The button with a class of the component it is a part of.
    pub(crate) fn placed(&self, class: &str) -> impl ToHtml {
        let icon_size = if self.size == Size::Small { 15 } else { 18 };
        let icon = move |icon: Option<Icon>| icon.map(|icon| icon.drawn(icon_size, "or-btn__icon"));
        let class = html_lazy! {
            "or-btn or-btn--" (self.variant.word()) " or-btn--" (self.size.word())
            @if self.full_width { " or-btn--full" }
            (class)
        };
        let content = html_lazy! {
            @if let Some(icon) = icon(self.icon) { (icon) }
            @if let Some(content) = &self.content { (content) } @else { (self.label) }
            @if let Some(icon) = icon(self.icon_after) { (icon) }
        };
        Pressable {
            name: self.name,
            press: self.press,
            form: self.form,
            disabled: self.disabled,
            closes: self.closes,
            busy: self.busy,
            needs: self.needs,
            alone: self.alone,
            pressed: self.pressed,
            expanded: self.expanded,
            controls: self.controls,
            described_by: self.described_by,
            id: self.id,
            ..Pressable::new(class, content)
        }
    }
}

impl ToHtml for Button<'_> {
    fn append_html_to(&self, output: &mut Output) {
        output.push(self.placed(""));
    }
}

/// A square control that shows nothing but an icon: in a toolbar, on a card, to close something.
///
/// The label is what a screen reader says and what appears when somebody points at it. It has no
/// default, so a control without a name does not compile.
///
/// ```
/// # use maud::html;
/// # use openrunic_ui::{Icon, IconButton, Press};
/// html! {
///     (IconButton {
///         press: Press::Open("/schedule?day=2026-08-13"),
///         ..IconButton::new(Icon::ChevronRight, "Next day")
///     })
/// }
/// # ;
/// ```
#[derive(Clone, Copy, Debug)]
pub struct IconButton<'a> {
    /// What it shows.
    pub icon: Icon,
    /// What it is called.
    pub label: &'a str,
    /// How much it weighs.
    pub variant: IconButtonVariant,
    /// How wide and high it is.
    pub size: Size,
    /// What happens when somebody presses it.
    pub press: Press<'a>,
    /// The id of the form it belongs to, when it does not stand inside that form.
    pub form: &'a str,
    /// Whether it can be pressed.
    pub disabled: bool,
    /// Whether it closes the dialog it stands in, as [`Button::closes`].
    pub closes: bool,
    /// The id of a text that says more about it.
    pub described_by: &'a str,
    /// Its own id.
    pub id: &'a str,
}

impl<'a> IconButton<'a> {
    /// A quiet control that sends the form it stands in.
    pub fn new(icon: Icon, label: &'a str) -> Self {
        Self {
            icon,
            label,
            variant: IconButtonVariant::default(),
            size: Size::default(),
            press: Press::default(),
            form: "",
            disabled: false,
            closes: false,
            described_by: "",
            id: "",
        }
    }

    /// The control with a class of the component it is a part of.
    pub(crate) fn placed(self, class: &str) -> impl ToHtml {
        let icon_size = match self.size {
            Size::Small => 16,
            Size::Medium => 19,
            Size::Large => 22,
        };
        let class = html_lazy! {
            "or-icon-btn or-icon-btn--" (self.variant.word()) " or-icon-btn--" (self.size.word())
            (class)
        };
        Pressable {
            name: self.label,
            title: self.label,
            press: self.press,
            form: self.form,
            disabled: self.disabled,
            closes: self.closes,
            described_by: self.described_by,
            id: self.id,
            ..Pressable::new(class, self.icon.drawn(icon_size, "or-icon-btn__icon"))
        }
    }
}

impl ToHtml for IconButton<'_> {
    fn append_html_to(&self, output: &mut Output) {
        output.push(self.placed(""));
    }
}

/// A link or a button with everything it can carry. Every control of the crate is written here, so
/// what one of them tells the browser program is what all of them tell it.
pub(crate) struct Pressable<'a, Class, Content> {
    pub class: Class,
    pub content: Content,
    /// The name, where the content does not say it.
    pub name: &'a str,
    pub title: &'a str,
    pub press: Press<'a>,
    pub form: &'a str,
    pub disabled: bool,
    pub closes: bool,
    pub busy: &'a str,
    pub needs: &'a str,
    pub alone: bool,
    pub pressed: Option<bool>,
    pub expanded: Option<bool>,
    pub controls: &'a str,
    pub described_by: &'a str,
    pub id: &'a str,
}

impl<Class, Content> Pressable<'_, Class, Content> {
    pub(crate) fn new(class: Class, content: Content) -> Self {
        Self {
            class,
            content,
            name: "",
            title: "",
            press: Press::Submit,
            form: "",
            disabled: false,
            closes: false,
            busy: "",
            needs: "",
            alone: false,
            pressed: None,
            expanded: None,
            controls: "",
            described_by: "",
            id: "",
        }
    }
}

impl<Class: ToHtml, Content: ToHtml> ToHtml for Pressable<'_, Class, Content> {
    fn append_html_to(&self, output: &mut Output) {
        let press = self.press;
        // The browser program goes by the field alone and would enable what has to stay disabled.
        let needs = given(self.needs).filter(|_| !self.disabled);
        output.push(html_lazy! {
            @if let Press::Open(address) | Press::Download(address) = press {
                // A link that cannot be followed has no address, so no key, no click and no new tab
                // leads anywhere. Without one it is not a link to a screen reader either, so it says
                // that it is one, and that it is not available.
                a class=(self.class) id=[given(self.id)]
                    href=[(!self.disabled).then_some(address)]
                    download[matches!(press, Press::Download(_))]
                    role=[self.disabled.then_some("link")]
                    aria-disabled=[self.disabled.then_some("true")]
                    aria-label=[given(self.name)] title=[given(self.title)]
                    aria-current=[self.pressed.filter(|pressed| *pressed)]
                    aria-expanded=[self.expanded] aria-controls=[given(self.controls)]
                    aria-describedby=[given(self.described_by)]
                    data-close[self.closes] {
                    (self.content)
                }
            } @else {
                @let sends = matches!(press, Press::Submit | Press::SubmitAs { .. });
                button class=(self.class) id=[given(self.id)]
                    type=(if sends { "submit" } else { "button" })
                    name=[if let Press::SubmitAs { name, .. } = press { Some(name) } else { None }]
                    value=[if let Press::SubmitAs { value, .. } = press { Some(value) } else { None }]
                    form=[given(self.form)]
                    formnovalidate[sends && self.closes]
                    popovertarget=[match press {
                        Press::Menu(id) | Press::CloseMenu(id) => Some(id),
                        _ => None,
                    }]
                    popovertargetaction=[matches!(press, Press::CloseMenu(_)).then_some("hide")]
                    aria-label=[given(self.name)] title=[given(self.title)]
                    aria-pressed=[self.pressed]
                    aria-expanded=[self.expanded] aria-controls=[given(self.controls)]
                    aria-describedby=[given(self.described_by)]
                    data-print[press == Press::Print]
                    data-stop[press == Press::Stop]
                    data-slash-open=[match press {
                        Press::Commands(field) => Some(format!("#{field}")),
                        _ => None,
                    }]
                    data-part=[if let Press::Part(part) = press { Some(part) } else { None }]
                    data-busy=[given(self.busy)]
                    data-needs=[needs.map(|field| format!("#{field}"))]
                    data-alone[self.alone]
                    data-close[self.closes]
                    disabled[self.disabled]
                    hidden[matches!(press, Press::Print | Press::Stop | Press::Commands(_))] {
                    (self.content)
                }
            }
        });
    }
}
