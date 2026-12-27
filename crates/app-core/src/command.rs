//! What the command palette can do on a page.

use maud::{Html, Output, ToHtml, html};
use openrunic_ui::{Icon, Press, Symbol};

/// One line of the command palette, for [`Page::commands`](crate::Page::commands).
///
/// It is a link or a button of the page itself, so the palette can do nothing that the page cannot. For
/// somewhere else on the same page, open its id: `Press::Open("#patients-search")`.
///
/// ```
/// # use maud::html;
/// use openrunic_app_core::Command;
/// use openrunic_ui::{Icon, Press};
///
/// let commands = html! {
///     (Command {
///         words: "roster, view, filter",
///         ..Command::new("show-active", Icon::Users, "Show active patients", Press::Open("/patients?view=active"))
///     })
///     (Command {
///         form: "form",
///         ..Command::new("register", Icon::UserPlus, "Register this patient", Press::Submit)
///     })
/// };
/// # assert!(commands.into_string().contains(r#"href="/patients?view=active""#));
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Command<'a> {
    /// Its id among the others of the page.
    pub id: &'a str,
    /// What stands before it.
    pub icon: Icon,
    /// What it does: a verb, and what it is done to.
    pub label: &'a str,
    /// What somebody might type instead, with commas between the words.
    pub words: &'a str,
    /// What happens when somebody chooses it: `Open`, `Download`, `Submit`, `SubmitAs` or `Print`.
    pub press: Press<'a>,
    /// The id of the form that it sends.
    pub form: &'a str,
}

impl<'a> Command<'a> {
    /// A command that is found by its label.
    #[must_use]
    pub fn new(id: &'a str, icon: Icon, label: &'a str, press: Press<'a>) -> Self {
        Self {
            id,
            icon,
            label,
            words: "",
            press,
            form: "",
        }
    }
}

impl ToHtml for Command<'_> {
    fn append_html_to(&self, output: &mut Output) {
        let id = format!("command-{}", self.id);
        let words = Some(self.words).filter(|words| !words.is_empty());
        let content = option(self.icon, self.label, None);
        output.push(match self.press {
            press @ (Press::Open(address) | Press::Download(address)) => html! {
                a class="or-palette__option" id=(id) role="option" tabindex="-1" href=(address)
                    download[matches!(press, Press::Download(_))]
                    data-label=(self.label) data-words=[words] { (content) }
            },
            press => {
                let (name, value) = match press {
                    Press::SubmitAs { name, value } => (Some(name), Some(value)),
                    _ => (None, None),
                };
                let prints = press == Press::Print;
                html! {
                    button class="or-palette__option" id=(id) role="option" tabindex="-1"
                        type=(if prints { "button" } else { "submit" }) name=[name] value=[value]
                        form=[Some(self.form).filter(|form| !form.is_empty())]
                        data-print[prints] hidden[prints]
                        data-label=(self.label) data-words=[words] { (content) }
                }
            }
        });
    }
}

/// What stands in an option of the palette: a command, a screen, or a patient with what tells them apart
/// from another one of the same name.
#[must_use]
pub fn option(icon: Icon, label: &str, more: Option<Html>) -> Html {
    html! {
        (Symbol { size: 16, class: "or-palette__icon", ..Symbol::new(icon) })
        span class="or-palette__label" { (label) }
        // Without the space a screen reader makes one word of the name and the number after it.
        @if let Some(more) = more { " " span class="or-palette__meta" { (more) } }
    }
}
