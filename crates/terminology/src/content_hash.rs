//! The hash that makes a load verifiable.

use std::fmt::{self, Write};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The hash of a file exactly as it was delivered.
///
/// A terminology load is the one place where a deployment imports a large, opaque file somebody
/// else wrote into its clinical database, and where getting the wrong one is both easy and quiet:
/// a truncated download or last year's release gives a table that looks fine and validates the
/// wrong codes. So the manifest states the hash of the file it describes.
///
/// Nothing is tidied first, so a deployer gets the same digits from `shasum -a 256`. The algorithm
/// is part of the value, so moving off SHA-256 one day changes data and does not reinterpret every
/// manifest ever written.
#[derive(Clone, Debug, Deserialize, Eq, JsonSchema, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ContentHash(#[schemars(regex(pattern = "^sha256:[0-9a-f]{64}$"))] String);

impl ContentHash {
    /// The hash of these bytes.
    #[must_use]
    pub fn of(content: &[u8]) -> Self {
        let mut hash = "sha256:".to_owned();
        for byte in Sha256::digest(content) {
            // Writing to a string cannot fail.
            let _ = write!(hash, "{byte:02x}");
        }
        Self(hash)
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
