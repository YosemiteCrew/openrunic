//! What whoever runs this server reads when something goes wrong.

use std::sync::Arc;

/// Where the lines go.
#[derive(Clone)]
pub(crate) struct Log(Arc<dyn Fn(&str) + Send + Sync>);

impl Log {
    /// `write` gets one line at a time, without its end.
    pub fn new(write: impl Fn(&str) + Send + Sync + 'static) -> Self {
        Self(Arc::new(write))
    }

    /// Writes one line, and only one: part of it may have come from outside, and a line break in it
    /// would let somebody write lines of their own.
    ///
    /// What somebody typed, searched for or was shown never goes in here, and neither does anything
    /// that lets somebody in.
    pub fn write(&self, message: &str) {
        let line: String = message
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        (self.0)(&line);
    }
}
