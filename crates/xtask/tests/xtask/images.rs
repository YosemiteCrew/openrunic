//! What the images are built from.

const API: &str = include_str!("../../../api/Dockerfile");
const WEB: &str = include_str!("../../../web/Dockerfile");

/// The instructions of a Dockerfile before its first image. What stands between them is for people.
fn begins_with(dockerfile: &str) -> Vec<&str> {
    let instructions = dockerfile
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    instructions
        .take_while(|line| !line.starts_with("FROM scratch"))
        .collect()
}

/// Docker follows instructions once for two files that begin with the same ones. A single word of difference and every
/// program is compiled a second time, which is most of what an installation takes.
#[test]
fn both_dockerfiles_begin_with_the_same_instructions_until_everything_is_compiled() {
    let build = begins_with(API);
    assert_eq!(build, begins_with(WEB));
    let last = build.last().unwrap();
    assert!(last.starts_with("RUN cargo auditable build"), "{last}");
}
