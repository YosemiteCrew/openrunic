//! Amounts as somebody would type them. How they are read is in `openrunic_web_claims::shared::cents`.

/// Cents as somebody would type them: `38`, or `38.50`.
pub(crate) fn typed(cents: i64) -> String {
    match (cents / 100, cents % 100) {
        (whole, 0) => whole.to_string(),
        (whole, part) => format!("{whole}.{part:02}"),
    }
}

#[cfg(test)]
mod tests;
