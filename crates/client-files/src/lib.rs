//! The program for the browser, built, as the two files a server sends.
//!
//! The build script of this crate compiles `openrunic-client` for the browser and writes the
//! script that starts it, so a server that depends on this crate always carries the program that
//! belongs to its pages, and building it takes nothing but cargo.

/// A file that is sent as it is.
#[derive(Clone, Copy, Debug)]
pub struct File {
    /// Its name, which contains a fingerprint of its content: under this name it never changes,
    /// so a browser may keep it for as long as it likes.
    pub name: &'static str,
    /// What the `Content-Type` header says.
    pub content_type: &'static str,
    /// What is in it.
    pub bytes: &'static [u8],
}

/// The script a page names in `<script type="module" src="...">`. It fetches [`PROGRAM`] from the
/// folder it came from itself, so both have to be served next to each other.
pub const SCRIPT: File = File {
    name: env!("OPENRUNIC_CLIENT_SCRIPT"),
    content_type: "text/javascript; charset=utf-8",
    bytes: include_bytes!(concat!(env!("OUT_DIR"), "/client.js")),
};

/// The program itself.
pub const PROGRAM: File = File {
    name: env!("OPENRUNIC_CLIENT_PROGRAM"),
    content_type: "application/wasm",
    bytes: include_bytes!(concat!(env!("OUT_DIR"), "/client.wasm")),
};
