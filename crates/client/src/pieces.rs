//! An answer that arrives bit by bit, cut into the pieces it is made of.
//!
//! Every piece is a `<template>`. The network cuts wherever it likes, in the middle of a tag or of
//! a letter, so nothing is handed on before a piece is complete.

const OPENS: &[u8] = b"<template";
const CLOSES: &[u8] = b"</template>";

/// Collects what arrives.
#[derive(Clone, Debug, Default)]
pub struct Pieces {
    waiting: Vec<u8>,
    /// How much of it has been looked at, and how many templates are open there.
    seen: usize,
    open: usize,
}

impl Pieces {
    /// Adds what has arrived and takes out every piece that is complete with it.
    pub fn take(&mut self, bytes: &[u8]) -> Vec<String> {
        self.waiting.extend_from_slice(bytes);
        let mut pieces = Vec::new();
        while let Some(rest) = self.waiting.get(self.seen..) {
            let Some(at) = rest.iter().position(|byte| *byte == b'<') else {
                self.seen = self.waiting.len();
                break;
            };
            let tag = rest.get(at..).unwrap_or_default();
            if OPENS.len() > tag.len() && OPENS.starts_with(tag)
                || CLOSES.len() > tag.len() && CLOSES.starts_with(tag)
            {
                self.seen += at;
                break;
            }
            if tag.starts_with(OPENS) {
                self.open += 1;
                self.seen += at + OPENS.len();
            } else if tag.starts_with(CLOSES) {
                self.open = self.open.saturating_sub(1);
                self.seen += at + CLOSES.len();
                if self.open == 0 {
                    let piece: Vec<u8> = self.waiting.drain(..self.seen).collect();
                    pieces.push(String::from_utf8_lossy(&piece).into_owned());
                    self.seen = 0;
                }
            } else {
                self.seen += at + 1;
            }
        }
        pieces
    }
}
