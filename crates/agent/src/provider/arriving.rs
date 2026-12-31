//! Server-sent events, which is how both kinds of endpoint send an answer while it is written.

use std::{collections::VecDeque, mem};

use reqwest::Response;

use super::endpoint::unreachable;
use crate::ModelError;

/// The most one answer may come to, in bytes. An answer is a few pages of text, so an endpoint that
/// sends more than this has gone wrong, and it must not take this program's memory with it.
const MOST: usize = 4 * 1024 * 1024;

/// What an endpoint sends, event by event.
pub(super) struct Arriving {
    response: Response,
    arrived: usize,
    /// The line that is not over yet.
    line: Vec<u8>,
    /// Whether the last line ended with a carriage return, so that a line feed still belongs to it.
    returned: bool,
    /// The data of the event that is not over yet.
    data: Option<String>,
    /// The data of those that are, and that nobody has asked for yet.
    events: VecDeque<String>,
}

impl Arriving {
    pub fn new(response: Response) -> Self {
        Self {
            response,
            arrived: 0,
            line: Vec::new(),
            returned: false,
            data: None,
            events: VecDeque::new(),
        }
    }

    /// The data of the next event, or none when the endpoint has ended the answer.
    ///
    /// An event that is not followed by an empty line was cut off, and what there is of it is not
    /// used.
    pub async fn next(&mut self) -> Result<Option<String>, ModelError> {
        loop {
            if let Some(event) = self.events.pop_front() {
                return Ok(Some(event));
            }
            let Some(bytes) = self.response.chunk().await.map_err(unreachable)? else {
                return Ok(None);
            };
            self.arrived += bytes.len();
            if self.arrived > MOST {
                return Err(ModelError::Unreadable("it did not end"));
            }
            // A line can end with a line feed, a carriage return, or both, and both can arrive apart.
            for byte in bytes {
                let returned = mem::replace(&mut self.returned, byte == b'\r');
                match byte {
                    b'\n' if returned => {}
                    b'\r' | b'\n' => self.end_line(),
                    byte => self.line.push(byte),
                }
            }
        }
    }

    /// Reads a line that is over. The name of an event is skipped, because the data says it too. So
    /// are the lines that only keep the connection open.
    fn end_line(&mut self) {
        let line = mem::take(&mut self.line);
        let line = String::from_utf8_lossy(&line);
        // Only the very first line can begin with a byte order mark, and it means nothing there.
        let line = line.trim_start_matches('\u{feff}');
        if line.is_empty() {
            let event = self.data.take().filter(|data| !data.is_empty());
            self.events.extend(event);
        } else if let Some(more) = line.strip_prefix("data:") {
            let more = more.strip_prefix(' ').unwrap_or(more);
            match &mut self.data {
                Some(data) => data.extend(["\n", more]),
                None => self.data = Some(more.to_owned()),
            }
        }
    }
}
