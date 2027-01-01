//! Whether a run was started from the tag that it is about.

use crate::support::Runner;

#[test]
fn a_run_is_only_about_the_tag_that_it_was_started_from() {
    let runner = Runner::new();
    let started_from =
        |reference| runner.ci(&["from-tag", "api-v0.6.0"], &[("GITHUB_REF", reference)]);
    let ran = started_from("refs/tags/api-v0.6.0");
    assert_eq!((ran.code, ran.out.as_str()), (Some(0), ""));

    // A branch can be called like the tag.
    for reference in [
        "refs/heads/main",
        "refs/heads/api-v0.6.0",
        "refs/tags/web-v0.6.0",
        "refs/tags/api-v0.6.0-rc.1",
        "refs/tags/api-v0.6",
        "api-v0.6.0",
    ] {
        let ran = started_from(reference);
        assert_eq!(ran.code, Some(1), "{reference}");
        let why = format!(
            "::error::This run was started from {reference}. Start it from refs/tags/api-v0.6.0.\n"
        );
        assert_eq!(ran.out, why);
    }
}

#[test]
fn what_is_not_told_is_not_taken_for_the_tag() {
    let runner = Runner::new();
    let tag = [("GITHUB_REF", "refs/tags/api-v0.6.0")];
    for (arguments, variables, why) in [
        (["from-tag"].as_slice(), tag.as_slice(), "it needs one tag."),
        (
            &["from-tag", "api-v0.6.0", "web-v0.6.0"],
            &tag,
            "it needs one tag.",
        ),
        (&["from-tag", "api-v0.6.0"], &[], "GITHUB_REF is not set."),
    ] {
        let ran = runner.ci(arguments, variables);
        assert_eq!(ran.code, Some(2), "{arguments:?}");
        assert_eq!(ran.out, format!("::error::from-tag could not run: {why}\n"));
    }
    // An input that nobody has filled in.
    assert_eq!(runner.ci(&["from-tag", ""], &tag).code, Some(1));
}
