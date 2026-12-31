//! What a field says after the page around it has changed.

/// What becomes of something that a page gives and a person changes: the text in a field, the tick
/// in a box, whether a section is open.
///
/// `given` is what the page said and `current` what is there now. `sent` is what was sent, if this
/// change of the page is the answer to it. `new` is what the new page says.
///
/// Whatever somebody did that the server has not seen stays. Everything else is what the server
/// says: a form that was accepted comes back empty, and a value the server corrected is corrected
/// on the screen.
#[must_use]
pub fn after_change<T: PartialEq>(given: &T, current: T, sent: Option<&T>, new: T) -> T {
    if *sent.unwrap_or(given) == current {
        new
    } else {
        current
    }
}
