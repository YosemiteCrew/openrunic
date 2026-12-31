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
    let mut steps = build.iter();
    assert!(steps.any(|step| step.starts_with("RUN cargo auditable build ")));
}

/// A program says nothing about the packages that it is made of. So the file with their licences is made for every
/// program, after all of them were compiled, and is wherever one of them is.
#[test]
fn every_image_has_the_licences_of_what_its_program_is_made_of() {
    for dockerfile in [API, WEB] {
        let (build, images) = dockerfile.split_once("\nFROM scratch").unwrap();
        let (_, step) = build.split_once("\nRUN cargo auditable build ").unwrap();
        let (_, step) = step.split_once(" -p openrunic-ci -- notices ").unwrap();
        let words: Vec<_> = step.split_whitespace().collect();
        let (file, programs) = words.split_first().unwrap();
        // The program that a browser runs is in the one that serves it.
        assert!(programs.contains(&"openrunic-client@wasm32-unknown-unknown"));
        for image in images.split("\nFROM scratch") {
            let licences = format!("\nCOPY --from=build /repo/{file} /usr/share/doc/openrunic/\n");
            assert!(image.contains(&licences), "{image}");
            let (_, program) = image
                .split_once("\nCOPY --from=build /repo/target/release/")
                .unwrap();
            let (program, _) = program.split_once(' ').unwrap();
            assert!(programs.contains(&program), "{program}");
        }
    }
}
