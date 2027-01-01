use super::best;

/// There is no language with a region yet, and the first one must not need a change in here.
#[test]
fn the_region_somebody_asks_for_counts_before_the_language_without_it() {
    let tags = ["en", "es", "es-MX"];
    assert_eq!(best("es-MX,es;q=0.9", &tags), Some("es-MX"));
    assert_eq!(best("es-mx", &tags), Some("es-MX"));
    assert_eq!(best("es-AR,en;q=0.9", &tags), Some("es"));
    assert_eq!(best("es;q=0.9,es-MX;q=0.8", &tags), Some("es"));
}
