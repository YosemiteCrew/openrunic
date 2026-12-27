//! Amounts as somebody would type them. How they are read is in `openrunic_web_claims::shared::cents`.

/// Cents as somebody would type them: `38`, or `38.50`.
pub(crate) fn typed(cents: i64) -> String {
    match (cents / 100, cents % 100) {
        (whole, 0) => whole.to_string(),
        (whole, part) => format!("{whole}.{part:02}"),
    }
}

#[cfg(test)]
mod tests {
    use openrunic_web_claims::shared::cents;

    use super::typed;

    #[test]
    fn what_a_field_is_filled_with_reads_as_the_same_amount() {
        for amount in [0, 5, 10, 99, 100, 3_850, 3_805, 2_147_483_647] {
            assert_eq!(cents(&typed(amount)), Some(amount));
        }
        assert_eq!(
            [typed(3_800), typed(3_805), typed(50)],
            ["38", "38.05", "0.50"]
        );
    }
}
