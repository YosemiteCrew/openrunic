//! The program that runs in the browser.
//!
//! Every page is made by a server and works without this program. With it, a link or a form no
//! longer replaces the page: only what differs changes, and focus, caret, scroll position and
//! what somebody has typed stay where they are. The README of this crate lists the attributes a
//! page uses to ask for anything more than that.
//!
//! What decides something is plain Rust in the modules below and is tested on any machine. The
//! part that touches the page is thin, exists only when the crate is built for a browser, and is
//! tested in one.

pub mod connection;
pub mod dictation;
pub mod fields;
pub mod idle;
pub mod keys;
pub mod language;
pub mod matching;
pub mod navigation;
pub mod options;
pub mod pieces;
pub mod reading_aloud;
pub mod realtime;
pub mod service;
pub mod slash;
pub mod text;

#[cfg(target_arch = "wasm32")]
mod browser;
