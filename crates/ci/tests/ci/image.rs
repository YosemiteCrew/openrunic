//! The steps to the image of a release, each by itself, and what goes wrong in them. `releases.rs` plays them one after
//! the other.

use crate::support::{Ran, Runner};

/// What a step is told once the image has its name and its digest.
const TOLD: [(&str, &str); 9] = [
    ("COMPONENT", "api"),
    ("DIGEST", "sha256:image"),
    ("GH_TOKEN", "made-up"),
    ("GITHUB_ACTOR", "testina"),
    ("GITHUB_REPOSITORY", "YosemiteCrew/openrunic"),
    ("GITHUB_REPOSITORY_OWNER", "YosemiteCrew"),
    ("GITHUB_SHA", "8e43b693e0b5d3a1f0c2b4d6e8fa0c1b2d3e4f50"),
    ("IMAGE", "ghcr.io/yosemitecrew/openrunic-api"),
    ("TAG", "api-v0.6.0"),
];

/// Takes a step as the workflow does.
fn step(runner: &Runner, name: &str) -> Ran {
    runner.ci(&["image", name], &TOLD)
}

/// The same with nothing on the path but the programs that stand in for others.
fn step_alone(runner: &Runner, name: &str) -> Ran {
    let programs = runner.path().join("programs").display().to_string();
    let variables = [TOLD.as_slice(), &[("PATH", &programs)]].concat();
    runner.ci(&["image", name], &variables)
}

#[test]
fn a_step_needs_all_that_it_is_about() {
    let runner = Runner::new();
    for (name, needs) in [
        ("name", ["TAG", "GITHUB_REPOSITORY_OWNER"].as_slice()),
        ("sign-in", &["GITHUB_ACTOR", "GH_TOKEN"]),
        ("look", &["IMAGE", "TAG"]),
        ("contents", &["IMAGE", "TAG"]),
        ("configuration", &["IMAGE", "TAG"]),
        ("digest", &["COMPONENT", "IMAGE", "TAG"]),
        ("verify", &["IMAGE", "TAG"]),
        ("summary", &["IMAGE", "DIGEST", "GITHUB_REPOSITORY"]),
    ] {
        for lacking in needs {
            let told = TOLD.map(|(name, is)| (name, if name == *lacking { "" } else { is }));
            let ran = runner.ci(&["image", name], &told);
            assert_eq!(ran.code, Some(2), "{name} without {lacking}");
            let why = format!("::error::image could not run: {lacking} is not set.\n");
            assert_eq!(ran.out, why, "{name}");
        }
    }
    for (name, program) in [
        ("sign-in", "docker"),
        ("look", "docker"),
        ("contents", "syft"),
        ("configuration", "docker"),
        ("digest", "docker"),
    ] {
        let ran = step_alone(&runner, name);
        assert_eq!(ran.code, Some(2), "{name}");
        let why = format!("::error::image could not run: {program} did not start: ");
        assert!(ran.out.starts_with(&why), "{name}: {}", ran.out);
    }
    for arguments in [
        ["image"].as_slice(),
        &["image", "undo"],
        &["image", "look", "name"],
    ] {
        let ran = runner.ci(arguments, &TOLD);
        assert_eq!(ran.code, Some(2), "{arguments:?}");
        assert!(
            ran.out
                .contains("image could not run: it needs one of name,")
        );
    }
}

#[test]
fn an_image_has_the_name_of_the_owner_and_of_its_component() {
    let named = |tag| {
        let runner = Runner::new();
        let ran = runner.ci(
            &["image", "name"],
            &[("TAG", tag), ("GITHUB_REPOSITORY_OWNER", "YosemiteCrew")],
        );
        (ran.code, ran.out, runner.read("variables"))
    };
    for (tag, component) in [("api-v0.6.0", "api"), ("web-v0.6.0-v2", "web")] {
        let variables =
            format!("COMPONENT={component}\nIMAGE=ghcr.io/yosemitecrew/openrunic-{component}\n");
        assert_eq!(named(tag), (Some(0), String::new(), variables));
    }
    let why = "::error::v0.6.0 is not a tag like api-v0.6.0, so there is no image for it.\n";
    assert_eq!(named("v0.6.0"), (Some(1), why.to_owned(), String::new()));
}

#[test]
fn the_registry_gets_the_token_where_nobody_else_can_read_it() {
    let docker = r#"echo "$*" > "$here/asked"
cat > "$here/token"
echo 'Login Succeeded'"#;
    let runner = Runner::new().with_program("docker", docker);
    let ran = step(&runner, "sign-in");
    assert_eq!(
        (ran.code, ran.out.as_str(), ran.err.as_str()),
        (Some(0), "Login Succeeded\n", "")
    );
    let asked = "login ghcr.io --username testina --password-stdin\n";
    assert_eq!(
        (runner.read("asked").as_str(), runner.read("token").as_str()),
        (asked, "made-up")
    );

    let docker = "cat > /dev/null\necho 'denied: denied' >&2\nexit 1";
    let ran = step(&Runner::new().with_program("docker", docker), "sign-in");
    assert_eq!(ran.code, Some(2));
    assert_eq!(ran.out, "::error::image could not run: denied: denied\n");
}

#[test]
fn a_tag_is_free_when_the_registry_has_said_so() {
    // It says what is in the file, and then ends like this.
    let registry = |says: &str, code: u32| {
        let docker = format!(
            r#"echo "$*" >> "$here/asked"
case "$1" in
buildx) cat "$here/says" >&2; exit {code} ;;
pull) if test -e "$here/is-lost"; then exit 1; fi ;;
esac"#
        );
        Runner::new()
            .with_program("docker", &docker)
            .with("says", says)
    };
    let look = "buildx imagetools inspect --raw ghcr.io/yosemitecrew/openrunic-api:api-v0.6.0\n";
    let fetch = "pull --quiet ghcr.io/yosemitecrew/openrunic-api:api-v0.6.0\n";

    let runner = registry(
        "ERROR: ghcr.io/yosemitecrew/openrunic-api:api-v0.6.0: not found\n",
        1,
    );
    assert_eq!(step(&runner, "look").code, Some(0));
    assert_eq!(runner.read("outputs"), "is-free=true\n");
    assert_eq!(runner.read("asked"), look);

    // Somebody has an image there, and it is fetched.
    let runner = registry("", 0);
    assert_eq!(step(&runner, "look").code, Some(0));
    assert_eq!(runner.read("outputs"), "");
    assert_eq!(runner.read("asked"), format!("{look}{fetch}"));
    let runner = registry("", 0).with("is-lost", "");
    assert_eq!(step(&runner, "look").code, Some(1));
    assert_eq!(runner.read("outputs"), "");

    for says in [
        "",
        "ERROR: unauthorized",
        "ERROR: failed to do request: dial tcp: lookup ghcr.io: host not found",
        "ERROR: ghcr.io/yosemitecrew/openrunic-api:api-v0.6.0: unexpected status: 503",
        // A part of an image that is there.
        "ERROR: ghcr.io/yosemitecrew/openrunic-api:api-v0.6.0@sha256:part: not found",
    ] {
        let runner = registry(says, 1);
        let ran = step(&runner, "look");
        assert_eq!(ran.code, Some(1), "{says}");
        let why = format!(
            "::error::It is not certain that ghcr.io/yosemitecrew/openrunic-api:api-v0.6.0 is not there: {says}\n"
        );
        assert_eq!(ran.out, why);
        assert_eq!(runner.read("outputs"), "", "{says}");
        assert_eq!(runner.read("asked"), look, "{says}");
    }
}

#[test]
fn an_image_that_does_not_say_what_is_in_it_is_refused() {
    let syft = r#"test "$*" = "scan docker:ghcr.io/yosemitecrew/openrunic-api:api-v0.6.0 -o json"
cat "$here/list""#;
    let with = |list: &str| Runner::new().with_program("syft", syft).with("list", list);
    let ours = r#"{"artifacts":[{"type":"apk"},{"type":"rust-crate"}]}"#;
    let ran = step(&with(ours), "contents");
    assert_eq!((ran.code, ran.out.as_str()), (Some(0), ""));

    let why = "::error::ghcr.io/yosemitecrew/openrunic-api:api-v0.6.0 does not say which crates our program was \
               built from.\n";
    for list in [
        "{\"artifacts\":[{\"type\":\"apk\"}]}\n",
        "{\"artifacts\":[]}\n",
        "",
    ] {
        let ran = step(&with(list), "contents");
        assert_eq!((ran.code, ran.out.as_str()), (Some(1), why), "{list}");
    }
    for list in ["{}\n", "no list\n"] {
        let ran = step(&with(list), "contents");
        assert_eq!(ran.code, Some(2), "{list}: {}", ran.out);
    }
    // The answer of one that failed does not count, however good it is.
    let is_lost = format!("{syft}\necho 'no space left on device' >&2\nexit 1");
    let ran = step(
        &Runner::new()
            .with_program("syft", &is_lost)
            .with("list", ours),
        "contents",
    );
    let why = "::error::image could not run: syft failed: no space left on device\n";
    assert_eq!((ran.code, ran.out.as_str()), (Some(2), why));
    let answers = r#"echo '{"artifacts":[{"type":"rust-crate"}]}'"#;
    let ran = step_alone(&Runner::new().with_program("syft", answers), "contents");
    assert_eq!(ran.code, Some(2));
    assert!(ran.out.contains("jq did not start"), "{}", ran.out);
}

/// Docker, which saves an image that has these files.
fn saved(files: &[(&str, &[u8])]) -> Runner {
    let docker = r#"test "$1 $2 $3" = "save ghcr.io/yosemitecrew/openrunic-api:api-v0.6.0 --output"
cp "$here/image.tar" "$4""#;
    let mut runner = Runner::new().with_program("docker", docker);
    let archive = runner.path().join("image.tar").display().to_string();
    let mut pack = vec!["-cf", &archive, "-C", "..", "--"];
    for (name, contents) in files {
        runner = runner.with(name, contents);
        pack.push(name);
    }
    runner.does("tar", &pack);
    runner
}

#[test]
fn the_configuration_is_taken_out_byte_for_byte() {
    let manifest = br#"[{"Config":"blobs/sha256/ours","RepoTags":null}]"#;
    let ours = b"{\"os\":\"linux\"}\xff\0  \n\n";
    let runner = saved(&[
        ("manifest.json", manifest),
        ("blobs/sha256/other", b"another"),
        ("blobs/sha256/ours", ours),
    ]);
    let ran = step(&runner, "configuration");
    assert_eq!((ran.code, ran.out.as_str()), (Some(0), ""), "{}", ran.err);
    let file = runner.path().join("work/target/image/api-v0.6.0.json");
    assert_eq!(std::fs::read(file).unwrap(), ours);

    // What nobody has taken out is not there to be signed.
    let refuses = |runner: &Runner, code| {
        let ran = step(runner, "configuration");
        assert_eq!(ran.code, Some(code), "{}", ran.out);
        assert!(
            !runner
                .path()
                .join("work/target/image/api-v0.6.0.json")
                .exists()
        );
        ran.out
    };
    refuses(&saved(&[("blobs/sha256/ours", ours)]), 2);
    refuses(&saved(&[("manifest.json", manifest)]), 2);
    for manifest in [b"[{}]".as_slice(), br#"[{"Config":""}]"#, b""] {
        let said = refuses(&saved(&[("manifest.json", manifest)]), 2);
        let why = "Docker does not say which file is the configuration.";
        assert!(said.contains(why), "{said}");
    }
    refuses(&saved(&[("manifest.json", b"nothing")]), 2);
    let is_lost = "echo 'No such image' >&2\nexit 1";
    refuses(&Runner::new().with_program("docker", is_lost), 1);
    // There is a file where the folder should be.
    let said = refuses(
        &saved(&[("manifest.json", manifest)]).with("work/target", ""),
        2,
    );
    assert!(said.contains("could not run: target/image: "), "{said}");
}

#[test]
fn the_digest_is_that_of_this_registry() {
    let docker = r#"test "$*" = "image inspect ghcr.io/yosemitecrew/openrunic-api:api-v0.6.0 --format \
{{range .RepoDigests}}{{println .}}{{end}}"
cat "$here/digests""#;
    let with = |digests: &str| {
        Runner::new()
            .with_program("docker", docker)
            .with("digests", digests)
    };
    let elsewhere = "elsewhere.example/ghcr.io/yosemitecrew/openrunic-api@sha256:a\n\
                     ghcr.io/yosemitecrew/openrunic-api-next@sha256:b\nghcrXio/yosemitecrew/openrunic-api@sha256:c\n";
    let here = "ghcr.io/yosemitecrew/openrunic-api@sha256:d\n";

    let runner = with(&format!("{elsewhere}{here}\n"));
    assert_eq!(step(&runner, "digest").code, Some(0));
    let told = "component=api\nimage=ghcr.io/yosemitecrew/openrunic-api\ndigest=sha256:d\n";
    assert_eq!(runner.read("outputs"), told);

    for (digests, number) in [
        (String::new(), 0),
        (elsewhere.to_owned(), 0),
        (
            format!("{here}ghcr.io/yosemitecrew/openrunic-api@sha256:e\n"),
            2,
        ),
    ] {
        let runner = with(&digests);
        let ran = step(&runner, "digest");
        assert_eq!(ran.code, Some(1), "{digests}");
        let why = format!(
            "::error::ghcr.io/yosemitecrew/openrunic-api:api-v0.6.0 has {number} digests in this registry, and not \
             one.\n"
        );
        assert_eq!(ran.out, why);
        assert_eq!(runner.read("outputs"), "");
    }
    let is_lost = "echo 'No such image' >&2\nexit 1";
    let ran = step(&Runner::new().with_program("docker", is_lost), "digest");
    let why = "::error::image could not run: docker failed: No such image\n";
    assert_eq!((ran.code, ran.out.as_str()), (Some(2), why));
}

#[test]
fn who_has_built_an_image_is_only_said_when_that_is_certain() {
    let run = "https://github.com/YosemiteCrew/openrunic/actions/runs/1/attempts/1";
    let gh = r#"cat "$here/run""#;
    let docker = r#"test "$*" = "manifest inspect --verbose ghcr.io/yosemitecrew/openrunic-api@sha256:image"
cat "$here/there""#;
    // The hash is that of the file.
    let there = r#"{"SchemaV2Manifest":{"config":{"digest":"sha256:ca3d163bab055381827226140568f3bef7eaac187cebd76878e0b63e9e442356"}}}"#;
    let with = |gh: &str, docker: &str| {
        Runner::new()
            .with("work/target/image/api-v0.6.0.json", "{}\n")
            .with("run", format!("{run}\n"))
            .with("there", there)
            .with_program("gh", gh)
            .with_program("docker", docker)
    };
    let ran = step(&with(gh, docker), "verify");
    let said = format!(
        "ghcr.io/yosemitecrew/openrunic-api:api-v0.6.0 is published already. It was built by {run}.\n"
    );
    assert_eq!((ran.code, ran.out), (Some(0), said));

    let is_silent = "echo 'i/o timeout' >&2\nexit 1";
    let who = "this workflow has built it from this tag";
    let alone = "nothing else is there with it";
    for (runner, above, what) in [
        (with(is_silent, docker), "gh failed: i/o timeout\n", who),
        (
            with(gh, docker).with("run", "\n"),
            "The signature does not say which run it was.\n",
            who,
        ),
        (with(gh, is_silent), "docker failed: i/o timeout\n", alone),
        (
            with(gh, docker).with("there", ""),
            "ghcr.io/yosemitecrew/openrunic-api@sha256:image is , and only \
             [\"sha256:ca3d163bab055381827226140568f3bef7eaac187cebd76878e0b63e9e442356\"] was verified.\n",
            alone,
        ),
    ] {
        let ran = step(&runner, "verify");
        assert_eq!(ran.code, Some(1), "{above}");
        let why = format!(
            "{above}::error::ghcr.io/yosemitecrew/openrunic-api:api-v0.6.0 is published already, and it could not be \
             verified that {what}. Nothing was changed. When it says above that somebody did not answer, run this \
             again. Otherwise see RELEASING.md.\n"
        );
        assert_eq!(ran.out, why);
    }
    // Nobody has worked out the hash.
    let ran = step(
        &with(gh, docker).with_program("sha256sum", "exit 1"),
        "verify",
    );
    assert_eq!(ran.code, Some(1));
    assert!(ran.out.starts_with("sha256sum failed: "), "{}", ran.out);
}

#[test]
fn the_page_of_the_run_says_how_to_verify_the_image() {
    let runner = Runner::new();
    assert_eq!(step(&runner, "summary").code, Some(0));
    let page = "\
### ghcr.io/yosemitecrew/openrunic-api

Digest: `sha256:image`

Before installing it (docs/verifying-releases.md):

```bash
gh attestation verify oci://ghcr.io/yosemitecrew/openrunic-api@sha256:image --repo YosemiteCrew/openrunic
```
";
    assert_eq!(runner.read("summary"), page);
}
