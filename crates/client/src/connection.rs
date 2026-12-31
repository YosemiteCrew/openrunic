//! Whether the server can be reached, and whether it can work.

/// What somebody at the desk has to know before they go on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connection {
    /// Everything works.
    Online,
    /// The server answers, and cannot do its work.
    Degraded,
    /// Nothing answers.
    Offline,
}

impl Connection {
    /// Reads the answer of the health address. `status` is `None` when there was no answer at all.
    /// A redirect or a page of something in between counts as no answer: it did not come from the
    /// server that was asked.
    #[must_use]
    pub fn read(browser_is_online: bool, status: Option<u16>) -> Self {
        match status {
            Some(200..=299) if browser_is_online => Self::Online,
            Some(503) if browser_is_online => Self::Degraded,
            _ => Self::Offline,
        }
    }

    /// The name the page uses for it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Degraded => "degraded",
            Self::Offline => "offline",
        }
    }
}
