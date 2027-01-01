//! Keys that press something on the page, and keys that belong to whoever is typing.

/// A key that was pressed, as the browser names it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pressed<'a> {
    /// The name of the key, or the character it stands for.
    pub key: &'a str,
    /// Whether Ctrl was held.
    pub ctrl: bool,
    /// Whether Cmd, or the Windows key, was held.
    pub meta: bool,
    /// Whether Alt was held.
    pub alt: bool,
    /// Whether Shift was held.
    pub shift: bool,
}

impl Pressed<'_> {
    /// Whether this is the key that `wanted` describes, such as `mod+k`: any of `mod`, `ctrl`,
    /// `alt` and `shift`, joined to a key with plus signs. `mod` is Cmd or Ctrl, whichever the
    /// person has.
    ///
    /// Shift is only looked at where it is asked for, because it is also held to type a `?`, and a
    /// `K` is the same key as a `k`. `typing` says that a field has the focus: there, a key
    /// without `mod`, `ctrl` or `alt` is a letter.
    #[must_use]
    pub fn is(&self, wanted: &str, typing: bool) -> bool {
        let mut parts: Vec<String> = wanted.split('+').map(str::to_lowercase).collect();
        let Some(key) = parts.pop().filter(|key| !key.is_empty()) else {
            return false;
        };
        let asks = |name: &str| parts.iter().any(|part| part == name);
        let either = asks("mod");
        let commands = if either {
            self.ctrl || self.meta
        } else {
            self.ctrl == asks("ctrl") && !self.meta
        };
        self.key.to_lowercase() == key
            && commands
            && self.alt == asks("alt")
            && (self.shift || !asks("shift"))
            && (!typing || either || asks("ctrl") || asks("alt"))
    }
}
