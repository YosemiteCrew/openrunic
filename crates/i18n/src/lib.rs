//! What openrunic says to people, in every language it speaks.
//!
//! The texts are in `languages/`, one folder for each language and one file for each area of the
//! apps. They are compiled into the program, so no file is read and no name is looked up while
//! somebody waits for a page. [`say!`] says one, [`counted!`] says one that has a number in it, and
//! [`message!`] is one that is said later. A name that does not exist, a value that is missing and
//! a value that nobody asked for do not compile.
//!
//! ```
//! use openrunic_i18n::{Language, counted, say};
//!
//! // From the headers `Cookie` and `Accept-Language` of the request.
//! let language = Language::for_request(None, Some("es,en;q=0.8"));
//!
//! assert_eq!(language.tag(), "es");
//! assert_eq!(say!(language, "nav.patients"), "Pacientes");
//! assert_eq!(
//!     say!(language, "shell.signedInAs", name = "A. Okafor"),
//!     "Sesión iniciada como A. Okafor"
//! );
//! ```
//!
//! # A text that is missing
//!
//! A language that lacks a text shows the one it was translated from. The two other answers are
//! worse. The name of the text, `chart.section.allergies`, could stand above a real allergy. An
//! empty text looks tidy, and that is why it would reach people: a label without words does not
//! look broken, and the value beside it belongs to nothing. On a list of medicines that is a dose
//! of nobody knows what.
//!
//! `es-MX` shows what `es` says before that. Somebody from Mexico who reads the Spanish of Spain
//! reads their own language with a few unfamiliar words.

/// The build script has read the files with it when the program is made, so only its tests are left.
#[cfg(test)]
mod catalogue;
mod choice;
mod format;
mod language;
mod message;
mod number;
mod placeholder;
mod plural;
#[cfg(test)]
mod tests;

pub use choice::LANGUAGE_COOKIE;
pub use language::{Coverage, Language};
pub use message::{Message, search_words};
pub use number::{NotANumber, Number, verbatim};

#[doc(hidden)]
pub use language::TEXTS;

/// A [`Message`]: a text by its name, and the names of the values it needs, in the order in which
/// they will be given.
///
/// ```
/// use openrunic_i18n::{Language, Message, message};
///
/// const TABS: [Message; 2] = [message!("chart.tab.summary"), message!("chart.tab.visits")];
/// const SIGNED_IN: Message<1> = message!("shell.signedInAs", name);
///
/// assert_eq!(TABS.map(|tab| Language::En.text(tab)), ["Summary", "Visits"]);
/// assert_eq!(Language::En.fill(SIGNED_IN, ["A. Okafor"]), "Signed in as A. Okafor");
/// ```
///
/// The compiler refuses a name that does not exist:
///
/// ```compile_fail
/// # use openrunic_i18n::{Message, message};
/// const TAB: Message = message!("chart.tab.sumary");
/// ```
///
/// It refuses a value that is missing. The sentence would read well without it, and that is the
/// danger: "Give  mg" was an instruction when it still had a number in it.
///
/// ```compile_fail
/// # use openrunic_i18n::{Message, message};
/// const SIGNED_IN: Message = message!("shell.signedInAs");
/// ```
///
/// And it refuses a value that the text does not have:
///
/// ```compile_fail
/// # use openrunic_i18n::{Message, message};
/// const SIGNED_IN: Message<1> = message!("shell.signedInAs", user);
/// ```
#[macro_export]
macro_rules! message {
    ($name:tt $(, $value:ident)* $(,)?) => {{
        // Constants with names, because `cargo check` looks at these and not at a `const` block.
        const VALUES: &[&str] = &[$(stringify!($value)),*];
        const MESSAGE: $crate::Message<{ VALUES.len() }> =
            match $crate::Message::new($crate::text_named!($name), [$(stringify!($value)),*]) {
                Ok(message) => message,
                Err(why) => panic!("{}", why),
            };
        MESSAGE
    }};
}

/// A text in a language: a `&'static str`, or a `String` when values are filled in.
///
/// A value is a text. A number has to be written by [`Language::number`], by
/// [`Language::exact_number`] or by [`verbatim`] first, and which of them is for whoever writes the
/// page to decide.
///
/// ```
/// use openrunic_i18n::{Language, say};
///
/// let name = String::from("A. Okafor");
///
/// assert_eq!(say!(Language::En, "shell.skipToContent"), "Skip to content");
/// assert_eq!(say!(Language::En, "shell.signedInAs", name = name), "Signed in as A. Okafor");
/// ```
///
/// ```compile_fail
/// # use openrunic_i18n::{Language, say};
/// say!(Language::En, "shell.signedInAs", name = 7);
/// ```
#[macro_export]
macro_rules! say {
    ($language:expr, $name:tt $(,)?) => {
        $language.text($crate::message!($name))
    };
    ($language:expr, $name:tt, $($value:ident = $text:expr),+ $(,)?) => {
        $language.fill($crate::message!($name, $($value),+), [$(AsRef::<str>::as_ref(&$text)),+])
    };
}

/// A text with a number in it: the name for one, the name for every other number, and the number,
/// which fills `{count}` the way the language writes it.
///
/// The language decides which of the two it is, and not `count == 1`. That is only the same in
/// languages that work like English.
///
/// ```
/// use openrunic_i18n::{Language, counted};
///
/// let events = |count: u32| {
///     counted!(Language::En, "admin.audit.summary.one", "admin.audit.summary.other", count)
/// };
///
/// assert_eq!(events(1), "1 event");
/// assert_eq!(events(1234), "1,234 events");
/// ```
///
/// Other values follow the number, as in [`say!`].
#[macro_export]
macro_rules! counted {
    ($language:expr, $one:tt, $other:tt, $count:expr $(, $value:ident = $text:expr)* $(,)?) => {{
        let (language, count) = ($language, $crate::Number::from($count));
        let message = language.plural(
            count.clone(),
            $crate::message!($one, count $(, $value)*),
            $crate::message!($other, count $(, $value)*),
        );
        language.fill(message, [&*language.number(count) $(, AsRef::<str>::as_ref(&$text))*])
    }};
}
