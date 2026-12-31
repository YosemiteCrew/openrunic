//! What the program remembers about controls on the page, each by its element.

use std::cell::RefCell;
use std::thread::LocalKey;

use web_sys::HtmlElement;

pub type Controls<C> = LocalKey<RefCell<Vec<(HtmlElement, C)>>>;

/// Does something with what is known about the control at this element, if anything is.
pub fn with<C, T>(
    controls: &'static Controls<C>,
    element: &HtmlElement,
    act: impl FnOnce(&mut C) -> T,
) -> Option<T> {
    controls.with_borrow_mut(|controls| {
        let mut controls = controls.iter_mut();
        let found = controls.find(|(other, _)| other == element);
        found.map(|(_, control)| act(control))
    })
}

/// Forgets the controls that are not on the page any more. Whatever hears or speaks calls into the
/// browser when it is dropped, so that never happens while the controls are borrowed.
pub fn forget_all_but<C>(controls: &'static Controls<C>, elements: &[HtmlElement]) {
    let gone = controls.with_borrow_mut(|controls| {
        let gone = controls.extract_if(.., |(element, _)| !elements.contains(element));
        gone.collect::<Vec<_>>()
    });
    drop(gone);
}
