/// Whether two entries are about one medicine, each by its code and its name. The codes say so, because one name can stand
/// for several strengths. The names do when one of the two has no code, and a blank one is none.
#[must_use]
pub fn is_same_medicine(one: (Option<&str>, &str), other: (Option<&str>, &str)) -> bool {
    let codes = [one.0, other.0].map(|code| code.filter(|code| !code.trim().is_empty()));
    match codes {
        [Some(one), Some(other)] => one == other,
        _ => one.1.trim().to_lowercase() == other.1.trim().to_lowercase(),
    }
}
