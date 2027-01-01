//! The question before something is signed, sent or taken back.

use maud::{Html, html};
use openrunic_i18n::{Language, say};
use openrunic_ui::{Button, ButtonVariant, Control, Modal, ModalWidth, Press};

/// Two buttons: one that does it, and one that leads back to where nothing has happened yet.
pub(crate) struct Question<'a> {
    pub title: &'a str,
    pub description: &'a str,
    /// What there is to look at before somebody answers.
    pub body: Html,
    /// The way back: what it is called and what it presses.
    pub back: (&'a str, Press<'a>),
    pub button: Button<'a>,
    /// Whether it warns of something that nobody can undo.
    pub alert: bool,
}

impl Question<'_> {
    pub fn draw(self, t: Language) -> Html {
        let (label, press) = self.back;
        html! {
            (Modal {
                alert: self.alert,
                width: ModalWidth::Decision,
                title: self.title,
                description: self.description,
                body: Some(self.body),
                close: Some(Control { label: say!(t, "common.close"), press }),
                footer: Some(html! {
                    (Button {
                        label,
                        variant: ButtonVariant::Ghost,
                        press,
                        closes: true,
                        ..Button::default()
                    })
                    (self.button)
                }),
                ..Modal::default()
            })
        }
    }
}

/// Sends the form with everything that was typed and says how far somebody is.
pub(crate) const fn step(value: &'static str) -> Press<'static> {
    Press::SubmitAs {
        name: "step",
        value,
    }
}
