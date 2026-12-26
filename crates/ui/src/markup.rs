//! What every component needs to write its markup.

/// Declares an enum together with the word that each of its values is in the class names of the
/// stylesheet, so that a value without a style cannot be added by accident.
macro_rules! words {
    ($(#[$about:meta])* $name:ident { $($(#[$meaning:meta])* $value:ident $word:literal,)* }) => {
        $(#[$about])*
        #[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
        pub enum $name {
            $($(#[$meaning])* $value,)*
        }

        impl $name {
            pub(crate) fn word(self) -> &'static str {
                match self {
                    $(Self::$value => $word,)*
                }
            }
        }
    };
}
pub(crate) use words;

/// The text, unless it is empty. An empty text counts as left out everywhere in this crate, so that a
/// page can pass on what it has without asking first.
pub(crate) fn given(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}
