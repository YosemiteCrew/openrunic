//! Which links and forms the program takes over, and where the answer leads.

/// An address, taken apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Address<'a> {
    /// Scheme, host and port, such as `https://example.org`.
    pub origin: &'a str,
    /// Path and query, such as `/patients?page=2`.
    pub page: &'a str,
    /// What stands behind the `#`, if there is one.
    pub place: Option<&'a str>,
}

impl<'a> Address<'a> {
    /// Takes a complete address apart, as the browser writes it. `None` for an address that leads
    /// to no server, such as `mailto:` or `tel:`.
    #[must_use]
    pub fn read(address: &'a str) -> Option<Self> {
        let (rest, place) = match address.split_once('#') {
            Some((rest, place)) => (rest, Some(place)),
            None => (address, None),
        };
        let host = rest.find("://")? + 3;
        let end = rest
            .get(host..)?
            .find(['/', '?'])
            .map_or(rest.len(), |at| host + at);
        Some(Self {
            origin: rest.get(..end)?,
            page: rest.get(end..)?,
            place,
        })
    }

    /// The path without the query.
    #[must_use]
    pub fn path(&self) -> &'a str {
        self.page.split('?').next().unwrap_or_default()
    }
}

/// Whether the program fetches the page a link leads to. It leaves to the browser what leads to
/// another server or another window, and a place on the page that is already there.
#[must_use]
pub fn takes_link(here: &str, to: &str, target: &str) -> bool {
    match (Address::read(here), Address::read(to)) {
        (Some(here), Some(to)) => {
            here.origin == to.origin
                && is_this_window(target)
                && (to.place.is_none() || here.page != to.page)
        }
        _ => false,
    }
}

/// Whether the program sends a form. A form with the method `dialog` is sent nowhere: it closes
/// its dialog, which the browser does.
#[must_use]
pub fn takes_form(here: &str, action: &str, target: &str, method: &str) -> bool {
    match (Address::read(here), Address::read(action)) {
        (Some(here), Some(action)) => {
            here.origin == action.origin
                && is_this_window(target)
                && !method.eq_ignore_ascii_case("dialog")
        }
        _ => false,
    }
}

fn is_this_window(target: &str) -> bool {
    target.is_empty() || target.eq_ignore_ascii_case("_self")
}

/// The address a form with the method `get` leads to: its fields take the place of the query.
#[must_use]
pub fn with_query(action: &str, query: &str) -> String {
    let end = action.find(['?', '#']).unwrap_or(action.len());
    let address = action.get(..end).unwrap_or(action);
    if query.is_empty() {
        address.to_owned()
    } else {
        format!("{address}?{query}")
    }
}

/// Whether an answer is a page. Anything else, such as a file to keep, is for the browser.
#[must_use]
pub fn is_page(content_type: &str) -> bool {
    let kind = content_type.split(';').next().unwrap_or_default();
    kind.trim().eq_ignore_ascii_case("text/html")
}

/// Why a page was fetched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Somebody followed a link, or sent a form that only asks.
    Followed,
    /// Somebody sent a form that changes something.
    Sent,
    /// Somebody picked another tab.
    Tab,
    /// Somebody picked or wrote something in a form that is sent at once, such as a switch.
    Switched,
    /// Somebody is typing into a form that answers while they type.
    Typing,
    /// Somebody is typing into a form that is looked over at an address of its own.
    Checking,
    /// Somebody went back or forward.
    History,
    /// Nobody did anything.
    Unasked,
}

/// What an answer does to the addresses the back button goes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum History {
    /// A new address is added.
    Push,
    /// The address changes in its place.
    Replace,
    /// The address stays.
    Keep,
}

impl Reason {
    /// Whether somebody waits for this page, so that it is said what it is, and what the browser
    /// has opened over the page before closes.
    #[must_use]
    pub fn is_awaited(self) -> bool {
        matches!(
            self,
            Self::Followed | Self::Sent | Self::Tab | Self::History
        )
    }

    /// Whether the page may say with `autofocus` where the focus goes. Somebody who types, walks
    /// along a strip of tabs or goes back has it where they want it.
    #[must_use]
    pub fn takes_focus(self) -> bool {
        matches!(self, Self::Followed | Self::Sent)
    }

    /// What happens to the address. `here` is the address of the page that is shown, `there` the
    /// one the answer came from, and `redirected` whether that is another one than was asked.
    #[must_use]
    pub fn history(self, here: &str, there: &str, redirected: bool) -> History {
        match self {
            Self::Unasked | Self::Checking => History::Keep,
            // What a form was sent to is no page that somebody could come back to.
            Self::Sent | Self::Switched if !redirected => History::Keep,
            Self::History | Self::Tab | Self::Typing | Self::Switched => History::Replace,
            Self::Followed | Self::Sent if here == there => History::Replace,
            Self::Followed | Self::Sent => History::Push,
        }
    }

    /// Whether the new page begins at its top. The same page under another query is still the same
    /// page: opening a dialog or a filter must not throw somebody to the top of a long list.
    #[must_use]
    pub fn starts_at_top(self, here: &str, there: &str) -> bool {
        self.is_awaited() && !is_same_page(here, there)
    }
}

/// What becomes of an answer that nobody waits for, while somebody goes on typing or reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// It is shown.
    Shown,
    /// The browser goes where it came from.
    Followed,
    /// The page stays as it is, and the connection is looked at.
    Dropped,
}

impl Reason {
    /// Decides that for an answer from `there` when `asked` was asked. `fits` says whether what was
    /// asked for is in it: the form somebody is typing into, or the part of the page it fills.
    #[must_use]
    pub fn fate(self, asked: &str, there: &str, status: u16, fits: bool) -> Fate {
        match self {
            // Somebody who is not signed in any more is sent somewhere else, and what they see
            // must not stay on the screen.
            Self::Typing | Self::Checking | Self::Unasked if !is_same_page(asked, there) => {
                Fate::Followed
            }
            // The same without a way to anywhere, and it may keep what was sent with it.
            Self::Typing | Self::Checking if status == 401 => Fate::Shown,
            // A page that says what went wrong must not take the place of half a form.
            Self::Typing | Self::Checking if !fits => Fate::Dropped,
            // What was there a moment ago is still better than nothing.
            Self::Unasked if status >= 500 => Fate::Dropped,
            _ => Fate::Shown,
        }
    }
}

/// Whether two addresses are the same page, whatever the query says.
#[must_use]
pub fn is_same_page(here: &str, there: &str) -> bool {
    match (Address::read(here), Address::read(there)) {
        (Some(here), Some(there)) => here.path() == there.path(),
        _ => false,
    }
}
