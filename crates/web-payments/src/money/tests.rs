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
