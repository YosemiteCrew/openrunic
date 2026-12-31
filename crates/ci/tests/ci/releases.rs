//! What becomes of a release when something in it breaks off.
//!
//! The steps are those of the workflows themselves. They run one after the other as GitHub runs them, with scripts in
//! the place of Docker, of the registry and of GitHub. What these know is in the folder of the runner.

use crate::support::Runner;
use saphyr_parser::{Event, Parser};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;
use std::{env, iter};

const IMAGES: &str = include_str!("../../../../.github/workflows/release-attest.yml");
const LISTS: &str = include_str!("../../../../.github/workflows/supply-chain.yml");
const RELEASE: &str = include_str!("../../../../.github/workflows/release.yml");

const COMMIT: &str = "8e43b693e0b5d3a1f0c2b4d6e8fa0c1b2d3e4f50";
const TAG: &str = "refs/tags/api-v0.6.0";
const WORKFLOW: &str = "release-attest.yml";

/// Docker and the registry. An image is an archive, called `machine` where it was made and `registry` where everybody
/// gets it. Each that is built is another one, and so is every archive that is saved of the same one, because Docker
/// writes into it where the image came from.
///
/// The registry only talks to somebody who has signed in.
const DOCKER: &str = r#"name=ghcr.io/yosemitecrew/openrunic-api
case "$1" in buildx | manifest | pull | push) test -e "$here/is-signed-in" ;; esac
case "$*" in
"login ghcr.io --username testina --password-stdin")
  test "$(cat)" = made-up
  touch "$here/is-signed-in" ;;
"buildx imagetools inspect --raw $name:api-v0.6.0")
  if test -e "$here/is-silent"; then echo 'ERROR: failed to do request: dial tcp: i/o timeout' >&2; exit 1; fi
  if ! test -e "$here/registry"; then echo "ERROR: $name:api-v0.6.0: not found" >&2; exit 1; fi
  echo '{}' ;;
"manifest inspect --verbose $name@sha256:"*)
  config=$(tar -xOf "$here/registry" manifest.json | jq -r '.[0].Config')
  test "$4" = "$name@sha256:$(basename "$config")"
  hash=$(tar -xOf "$here/registry" "$config" | sha256sum)
  jq "$(cat "$here/there")" <<END
[{"Descriptor":{"platform":{"os":"linux"}},"OCIManifest":{"config":{"digest":"sha256:${hash%% *}"}}},
 {"Descriptor":{"platform":{"os":"unknown"}},"OCIManifest":{"config":{"digest":"sha256:the-statement"}}}]
END
  ;;
"pull --quiet $name:api-v0.6.0") cp "$here/registry" "$here/machine" ;;
"build --file crates/api/Dockerfile --tag $name:api-v0.6.0 .")
  echo built >> "$here/done"
  "$here/programs/image" "$(grep -c built "$here/done")" "$here/machine" ;;
"save $name:api-v0.6.0 --output "*)
  cp "$here/machine" "$4"
  echo $$ >> "$4" ;;
"push $name:api-v0.6.0")
  if test -e "$here/is-lost-before"; then rm "$here/is-lost-before"; kill -9 $$; fi
  cp "$here/machine" "$here/registry"
  echo pushed >> "$here/done"
  if test -e "$here/is-lost-after"; then rm "$here/is-lost-after"; kill -9 $$; fi ;;
"image inspect $name:api-v0.6.0 --format {{range .RepoDigests}}{{println .}}{{end}}")
  echo 'elsewhere.example/openrunic-api@sha256:another'
  echo "$name@sha256:$(basename "$(tar -xOf "$here/machine" manifest.json | jq -r '.[0].Config')")" ;;
*) echo "nothing stands in for docker $*" >&2; exit 1 ;;
esac"#;

/// Makes the image with this number, as an archive in this place.
const IMAGE: &str = r#"made=$(mktemp -d)
mkdir -p "$made/blobs/sha256"
echo "{\"image\":\"$1\"}" > "$made/blobs/sha256/image-$1"
echo "[{\"Config\":\"blobs/sha256/image-$1\"}]" > "$made/manifest.json"
tar -cf "$2" -C "$made" manifest.json blobs
rm -r "$made""#;

const SYFT: &str = r#"case "$1 $2 $3" in
"scan docker:ghcr.io/yosemitecrew/openrunic-api:api-v0.6.0 -o")
  test "$4" = json
  cat "$here/inside" ;;
"scan registry:ghcr.io/yosemitecrew/openrunic-api@sha256:image-"*)
  echo "$2 as ${4%%=*}" > "${4#*=}"
  echo "$2 as ${6%%=*}" > "${6#*=}" ;;
*) echo "nothing stands in for syft $*" >&2; exit 1 ;;
esac"#;

/// What the crates of the repository say of themselves.
const CARGO: &str = r#"test "$*" = "metadata --no-deps --format-version 1"
cat "$here/crates""#;

/// GitHub: who has signed for what, the tags, the releases with their files, and the runs of the other workflows. In
/// the place of a file is the state it is in, and how large it is. One whose upload broke off is on the list as well.
///
/// The real one does nothing without a token, and most of what it does is about the repository in `GH_REPO`.
const GH: &str = r#"test "$GH_TOKEN" = made-up
case "$1" in release | run | workflow) test "$GH_REPO" = YosemiteCrew/openrunic ;; esac
case "$1 $2" in
"attestation verify")
  file=$3
  shift 3
  for signed in "$here"/signed/*; do
    if cmp -s "$file" "$signed/file" && test "$1 $2 $3 $4 $5 $6 $7 $8" = "$(cat "$signed/by")"; then
      jq -r "${12}" "$signed/said"
      exit
    fi
  done
  echo 'Error: HTTP 404: Not Found' >&2
  exit 1 ;;
"api repos/YosemiteCrew/openrunic/git/ref/tags/"*)
  if ! test -e "$here/tags/${2##*/}"; then echo '{"message":"Not Found"}'; exit 1; fi
  jq -r "$4" "$here/tags/${2##*/}" ;;
"api repos/YosemiteCrew/openrunic/git/refs")
  echo "{\"object\":{\"sha\":\"${6#sha=}\"}}" > "$here/tags/${4##*/}"
  echo "made ${4#ref=}" >> "$here/done" ;;
"api --method")
  for filter; do :; done
  jq -r "$filter" "$here/checks" ;;
"release view")
  if ! test -d "$here/releases/$3"; then echo 'release not found' >&2; exit 1; fi
  for file in "$here/releases/$3"/*; do
    if test -e "$file"; then
      jq -n --arg name "${file##*/}" --arg is "$(cat "$file")" \
        '$is | split(" ") | {$name, state: .[0], size: (.[1] | tonumber)}'
    fi
  done | jq -s '{assets: ., isDraft: false}' | jq -r "$7" ;;
"release create")
  test -e "$here/tags/$3"
  mkdir "$here/releases/$3"
  echo "published $3" >> "$here/done" ;;
"release upload")
  release="$here/releases/$3"
  shift 3
  for file; do
    if test "$file" != --clobber; then echo "uploaded $(($(wc -c < "$file")))" > "$release/${file##*/}"; fi
  done ;;
"run list")
  runs="$here/runs/$4-$6"
  if ! test -e "$runs"; then echo '[]' > "$runs"; fi
  jq --arg asked "$8" 'map(with_entries(select(.key | IN($asked | split(",")[]))))' "$runs" | jq -r "${10}" ;;
"run rerun")
  if test -e "$here/is-over"; then echo "run $3 cannot be rerun" >&2; exit 1; fi
  echo "again $3 $4" >> "$here/done" ;;
"workflow run") echo "started $3 $4 $5 $6 $7" >> "$here/done" ;;
*) echo "nothing stands in for gh $*" >&2; exit 1 ;;
esac"#;

type Texts = BTreeMap<String, String>;

/// A workflow as it is written. This is all of YAML that they use.
fn read(text: &str) -> Value {
    fn next<'a>(events: &mut dyn Iterator<Item = Event<'a>>) -> Option<Value> {
        match events.next()? {
            Event::Scalar(text, ..) => Some(Value::String(text.into_owned())),
            Event::SequenceStart(..) => {
                Some(Value::Array(iter::from_fn(|| next(events)).collect()))
            }
            Event::MappingStart(..) => {
                let mut all = Map::new();
                while let Some(Value::String(key)) = next(events) {
                    all.insert(key, next(events).unwrap());
                }
                Some(Value::Object(all))
            }
            Event::SequenceEnd | Event::MappingEnd => None,
            other => panic!("nothing reads {other:?}"),
        }
    }
    let events = Parser::new_from_str(text).map(|event| event.unwrap().0);
    let begins = |event: &Event<'_>| matches!(event, Event::StreamStart | Event::DocumentStart(_));
    next(&mut events.skip_while(begins)).unwrap()
}

/// A text with what its expressions stand for.
fn filled(text: &str, known: &Texts) -> String {
    let mut parts = text.split("${{ ");
    let mut filled = parts.next().unwrap().to_owned();
    for part in parts {
        let (name, rest) = part.split_once(" }}").unwrap();
        let value = known.get(name);
        filled += value.unwrap_or_else(|| panic!("nothing says what {name} is"));
        filled += rest;
    }
    filled
}

/// The same for every entry of a map, or of none.
fn all_filled(entries: &Value, known: &Texts) -> Texts {
    let entries = entries.as_object().into_iter().flatten();
    entries
        .map(|(name, text)| (name.clone(), filled(text.as_str().unwrap(), known)))
        .collect()
}

/// The lines `name=value` that a step has left for the ones after it.
fn left(file: &str) -> Vec<(String, String)> {
    let lines = file.lines().map(|line| line.split_once('=').unwrap());
    lines
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

/// Whether a step is run, by an output of one before it or the lack of it.
fn is_due(condition: &Value, known: &Texts) -> bool {
    let Some(condition) = condition.as_str() else {
        return true;
    };
    let name = condition.trim_start_matches("${{ ").trim_end_matches(" }}");
    let bare = name.trim_start_matches('!');
    assert!(bare.starts_with("steps."), "nothing decides {condition}");
    known.contains_key(bare) == (bare == name)
}

/// Copies the files of a folder into another one.
fn copy_files(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for file in fs::read_dir(from).unwrap() {
        let file = file.unwrap();
        fs::copy(file.path(), to.join(file.file_name())).unwrap();
    }
}

/// What there is besides the steps, in the folder of the runner.
struct World(Runner);

impl World {
    /// Everything is in order in it, nothing was released, and nobody has asked for anything.
    fn new() -> Self {
        let programs = [
            ("cargo", CARGO),
            ("docker", DOCKER),
            ("gh", GH),
            ("image", IMAGE),
            ("syft-to-install", SYFT),
        ];
        let made = programs.iter().fold(Runner::new(), |made, (name, script)| {
            made.with_program(name, script)
        });
        for folder in ["signed", "tags", "releases", "runs"] {
            fs::create_dir(made.path().join(folder)).unwrap();
        }
        let crates = json!({ "packages": [
            { "name": "openrunic-api", "version": "0.6.0" },
            { "name": "openrunic-web", "version": "0.6.0" },
        ] });
        let passed = json!([{ "conclusion": "success" }]);
        let checks = json!({ "check_runs": passed, "workflow_runs": passed });
        let inside = json!({ "artifacts": [{ "type": "apk" }, { "type": "rust-crate" }] });
        // What the registry has under a digest is the image and the statement of who built it.
        Self(made)
            .with("there", ".")
            .with("inside", inside.to_string())
            .with("crates", crates.to_string())
            .with("checks", checks.to_string())
            .with("notes", "## What this release does not do\n")
    }

    fn with(self, name: &str, contents: impl AsRef<[u8]>) -> Self {
        Self(self.0.with(name, contents))
    }

    /// Has the steps after this find this program under this name.
    fn install(&self, name: &str, program: &Path) {
        let place = self.0.path().join("programs").join(name);
        let _ = fs::remove_file(&place);
        symlink(program, place).unwrap();
    }

    /// What was done in it, one after the other.
    fn done(&self) -> Vec<String> {
        self.0.read("done").lines().map(str::to_owned).collect()
    }

    /// Has GitHub sign for a file, as this workflow in this run. The run is what the signature tells of it.
    fn sign(&self, file: &[u8], workflow: &str, reference: &str, commit: &str, run: &str) {
        let folder = self.0.path().join("signed").join(run);
        fs::create_dir(&folder).unwrap();
        let by = format!(
            "--repo YosemiteCrew/openrunic \
             --signer-workflow YosemiteCrew/openrunic/.github/workflows/{workflow} \
             --source-ref {reference} --source-digest {commit}"
        );
        let run =
            format!("https://github.com/YosemiteCrew/openrunic/actions/runs/{run}/attempts/1");
        let said = json!([{ "verificationResult": { "signature": { "certificate": {
            "runInvocationURI": run
        } } } }]);
        fs::write(folder.join("file"), file).unwrap();
        fs::write(folder.join("by"), by).unwrap();
        fs::write(folder.join("said"), said.to_string()).unwrap();
    }

    /// Does what an action does, as far as the steps after it can tell. Answers whether that has succeeded.
    fn act(&self, action: &str, with: &Texts, reference: &str, run: &str) -> bool {
        let here = self.0.path();
        let work = here.join("work");
        let is_ours = action.starts_with("./");
        assert!(
            !is_ours || work.join("docs").exists(),
            "{action} is not there yet"
        );
        let kept = || here.join("artifacts").join(&with["name"]);
        match action {
            "actions/checkout" => {
                fs::create_dir_all(work.join("docs/releases")).unwrap();
                fs::copy(here.join("notes"), work.join("docs/releases/0.6.0.md")).unwrap();
            }
            "./.github/actions/rust" => {}
            "./.github/actions/ci" => self.install("ci", Path::new(env!("CARGO_BIN_EXE_ci"))),
            "./.github/actions/install" => {
                for name in with["programs"].split(' ') {
                    self.install(name, &here.join(format!("programs/{name}-to-install")));
                }
            }
            "actions/upload-artifact" => copy_files(&work.join(&with["path"]), &kept()),
            "actions/download-artifact" => copy_files(&kept(), &work.join(&with["path"])),
            "actions/attest-build-provenance" | "actions/attest" => {
                if here.join("is-not-signing").exists() {
                    return false;
                }
                if let Some(path) = with.get("subject-path") {
                    let file = fs::read(work.join(path)).unwrap();
                    self.sign(&file, WORKFLOW, reference, COMMIT, run);
                } else {
                    assert_eq!(with["push-to-registry"], "true");
                    assert!(here.join("is-signed-in").exists());
                    let list = with.get("sbom-path");
                    assert!(list.is_none_or(|list| work.join(list).exists()));
                    let what = list.map_or("where it came from", String::as_str);
                    let (image, digest) = (&with["subject-name"], &with["subject-digest"]);
                    let done = OpenOptions::new().append(true).open(here.join("done"));
                    writeln!(done.unwrap(), "signed for {image}@{digest}: {what}").unwrap();
                }
            }
            other => panic!("nothing stands in for {other}"),
        }
        true
    }

    /// Runs the steps of a job until one fails. Answers what they have said and, when none has failed, the outputs of
    /// the job.
    fn run(
        &self,
        workflow: &str,
        job: &str,
        reference: &str,
        run: &str,
    ) -> (String, Option<Texts>) {
        let workflow = read(workflow);
        let steps = &workflow["jobs"][job];
        let here = self.0.path();
        let work = here.join("work");
        // Every job has a machine of its own. It has neither our code nor what an action of ours installs.
        let _ = fs::remove_file(here.join("machine"));
        let _ = fs::remove_file(here.join("is-signed-in"));
        let _ = fs::remove_dir_all(&work);
        fs::create_dir(&work).unwrap();
        for name in ["ci", "syft"] {
            self.install(name, Path::new("/usr/bin/false"));
        }

        // Every step is told this as a variable too.
        let of_run = [
            ("actor", "testina"),
            ("ref", reference),
            ("repository", "YosemiteCrew/openrunic"),
            ("repository_owner", "YosemiteCrew"),
            ("sha", COMMIT),
        ];
        let known = of_run.map(|(name, is)| (format!("github.{name}"), is.to_owned()));
        let mut known: Texts = known.into();
        for (name, is) in [
            ("github.event.release.tag_name || inputs.tag", "api-v0.6.0"),
            (
                "github.event.release.tag_name || inputs.release_tag",
                "api-v0.6.0",
            ),
            ("github.token", "made-up"),
            ("inputs.version", "0.6.0"),
        ] {
            known.insert(name.to_owned(), is.to_owned());
        }
        known.extend(left(&self.0.read("needs")));
        let mut variables = all_filled(&workflow["env"], &known);
        variables.extend(all_filled(&steps["env"], &known));
        let mut said = String::new();
        for step in steps["steps"].as_array().unwrap() {
            if !is_due(&step["if"], &known) {
                continue;
            }
            for (name, value) in &variables {
                known.insert(format!("env.{name}"), value.clone());
            }
            if let Some(action) = step["uses"].as_str() {
                let action = action.split('@').next().unwrap();
                if !self.act(action, &all_filled(&step["with"], &known), reference, run) {
                    return (said, None);
                }
                continue;
            }
            let (outputs, later) = (here.join("outputs"), here.join("later"));
            fs::write(&outputs, "").unwrap();
            fs::write(&later, "").unwrap();
            let programs = here.join("programs").display().to_string();
            // Of the computer that this test runs on it has the programs, the place for the coverage, and nothing else.
            let ran = Command::new("bash")
                .args(["--noprofile", "--norc", "-eo", "pipefail", "-c"])
                .arg(step["run"].as_str().unwrap())
                .current_dir(&work)
                .env_clear()
                .envs(env::vars_os().filter(|(name, _)| name == "LLVM_PROFILE_FILE"))
                .env("PATH", format!("{programs}:{}", env::var("PATH").unwrap()))
                .envs(of_run.map(|(name, is)| (format!("GITHUB_{}", name.to_uppercase()), is)))
                .env("GITHUB_OUTPUT", &outputs)
                .env("GITHUB_ENV", &later)
                .env("GITHUB_STEP_SUMMARY", here.join("summary"))
                .envs(&variables)
                .envs(all_filled(&step["env"], &known))
                .output()
                .unwrap();
            said += &String::from_utf8(ran.stdout).unwrap();
            said += &String::from_utf8(ran.stderr).unwrap();
            if !ran.status.success() {
                return (said, None);
            }
            variables.extend(left(&fs::read_to_string(&later).unwrap()));
            let id = step["id"].as_str().unwrap_or_default();
            for (name, value) in left(&fs::read_to_string(&outputs).unwrap()) {
                known.insert(format!("steps.{id}.outputs.{name}"), value);
            }
        }
        let told = all_filled(&steps["outputs"], &known);
        let needs = told
            .iter()
            .map(|(name, value)| format!("needs.{job}.outputs.{name}={value}\n"));
        fs::write(here.join("needs"), needs.collect::<String>()).unwrap();
        (said, Some(told))
    }

    /// Publishes the image of the tag, in the run with this number.
    fn publish(&self, run: &str) -> (String, Option<Texts>) {
        self.run(IMAGES, "publish", TAG, run)
    }

    /// Makes the release, and answers whether that came to its end.
    fn release(&self) -> bool {
        self.run(RELEASE, "release", "refs/heads/main", "1")
            .1
            .is_some()
    }
}

/// What the jobs after the one that publishes are told of the image with this number.
fn image(number: u32) -> Option<Texts> {
    let told = [
        ("component", "api".to_owned()),
        ("image", "ghcr.io/yosemitecrew/openrunic-api".to_owned()),
        ("digest", format!("sha256:image-{number}")),
    ];
    Some(told.map(|(name, is)| (name.to_owned(), is)).into())
}

#[test]
fn a_run_that_is_lost_after_the_registry_has_the_image_goes_on_with_it() {
    let world = World::new().with("is-lost-after", "");
    assert_eq!(world.publish("1").1, None);
    assert_eq!(world.done(), ["built", "pushed"]);

    // It is run again, or somebody has started another one.
    for run in ["1", "2"] {
        let (said, told) = world.publish(run);
        assert_eq!(told, image(1), "{said}");
        assert!(
            said.contains(
                "It was built by https://github.com/YosemiteCrew/openrunic/actions/runs/1/"
            ),
            "{said}"
        );
    }
    assert_eq!(world.done(), ["built", "pushed"]);
}

#[test]
fn a_run_that_is_lost_before_the_registry_has_the_image_builds_another() {
    let world = World::new().with("is-lost-before", "");
    assert_eq!(world.publish("1").1, None);
    assert_eq!(world.publish("2").1, image(2));
    assert_eq!(world.done(), ["built", "built", "pushed"]);
}

#[test]
fn an_image_that_was_not_built_here_from_this_tag_is_left_as_it_is_and_refused() {
    let other = "0".repeat(40);
    for by in [
        None,
        Some(("ci.yaml", TAG, COMMIT)),
        Some((WORKFLOW, "refs/tags/api-v0.5.0", COMMIT)),
        Some((WORKFLOW, TAG, other.as_str())),
    ] {
        let world = World::new();
        let there = world.0.path().join("registry");
        let image = world.0.path().join("programs/image");
        let made = ["7", there.to_str().unwrap()];
        world.0.does(image.to_str().unwrap(), &made);
        let before = fs::read(&there).unwrap();
        if let Some((workflow, reference, commit)) = by {
            world.sign(b"{\"image\":\"7\"}\n", workflow, reference, commit, "7");
        }
        let (said, told) = world.publish("8");
        assert_eq!(told, None);
        let why = "could not be verified that this workflow has built it from this tag. Nothing was changed.";
        assert!(said.contains(why), "{said}");
        assert_eq!(world.done(), [""; 0]);
        assert!(fs::read(&there).unwrap() == before);
    }
}

#[test]
fn an_image_is_not_taken_for_ours_with_one_for_another_machine_beside_it() {
    let world = World::new().with("is-lost-after", "");
    assert_eq!(world.publish("1").1, None);
    // One for another machine, one that does not say for which, one that has no configuration, another in the place
    // of ours, the statement alone, and no answer. The last is what a registry says of an image that has nothing
    // beside it.
    let other = r#"{"OCIManifest":{"config":{"digest":"sha256:other"}}}"#;
    for (there, is_ours) in [
        (
            format!(r#". + [{other} * {{"Descriptor":{{"platform":{{"os":"linux"}}}}}}]"#),
            false,
        ),
        (format!(". + [{other}]"), false),
        (
            r#". + [{"OCIManifest":{"config":{"digest":""}}}]"#.to_owned(),
            false,
        ),
        (
            r#".[0].OCIManifest.config.digest = "sha256:other""#.to_owned(),
            false,
        ),
        (".[1:]".to_owned(), false),
        ("empty".to_owned(), false),
        (".[0]".to_owned(), true),
    ] {
        fs::write(world.0.path().join("there"), &there).unwrap();
        let (said, told) = world.publish("2");
        assert_eq!(told, is_ours.then(|| image(1)).flatten(), "{there}: {said}");
        let why = "could not be verified that nothing else is there with it. Nothing was changed.";
        assert_eq!(said.contains(why), !is_ours, "{there}: {said}");
    }
    assert_eq!(world.done(), ["built", "pushed"]);
}

#[test]
fn nothing_is_published_that_nobody_has_signed_for() {
    let world = World::new().with("is-not-signing", "");
    assert_eq!(world.publish("1").1, None);
    assert_eq!(world.done(), ["built"]);
}

#[test]
fn nothing_is_published_that_does_not_say_what_is_in_it() {
    let world = World::new().with("inside", r#"{"artifacts":[{"type":"apk"}]}"#);
    let (said, told) = world.publish("1");
    assert_eq!(told, None);
    assert!(said.contains("does not say which crates"), "{said}");
    assert_eq!(world.done(), ["built"]);
}

#[test]
fn a_registry_that_does_not_answer_has_not_said_that_the_tag_is_free() {
    let world = World::new().with("is-silent", "");
    let (said, told) = world.publish("1");
    assert_eq!(told, None);
    assert!(said.contains("It is not certain that"), "{said}");
    assert_eq!(world.done(), [""; 0]);
}

#[test]
fn an_image_is_only_built_from_its_tag() {
    let world = World::new();
    let (said, told) = world.run(IMAGES, "publish", "refs/heads/main", "1");
    assert_eq!(told, None);
    assert!(
        said.contains("Start it from refs/tags/api-v0.6.0."),
        "{said}"
    );
    assert!(!world.0.path().join("is-signed-in").exists());
    assert_eq!(world.done(), [""; 0]);
}

#[test]
fn a_version_is_only_released_when_everything_is_ready_for_it() {
    let check = |world: World, reference| world.run(RELEASE, "check", reference, "1");
    let (said, told) = check(World::new(), "refs/heads/main");
    assert!(told.is_some(), "{said}");

    let (said, told) = check(World::new(), "refs/heads/dev");
    assert_eq!(told, None);
    assert!(said.contains("only made from main."), "{said}");

    let before = json!({ "packages": [{ "name": "openrunic-api", "version": "0.5.0" }] });
    let at_it = json!({ "check_runs": [{ "conclusion": null }] });
    let not_in_order = json!({
        "check_runs": [{ "conclusion": "success" }],
        "workflow_runs": [{ "conclusion": "failure" }],
    });
    for (file, contents, why) in [
        ("crates", before.to_string(), "openrunic-api is 0.5.0"),
        ("notes", "What is new\n".to_owned(), "There is no section"),
        ("checks", at_it.to_string(), "CI Required on"),
        ("checks", not_in_order.to_string(), "Supply Chain on"),
    ] {
        let (said, told) = check(World::new().with(file, contents), "refs/heads/main");
        assert_eq!(told, None, "{file}: {said}");
        assert!(said.contains(why), "{file}: {said}");
    }
}

#[test]
fn a_release_is_complete_when_the_other_workflows_have_come_to_their_end() {
    let world = World::new()
        .with("artifacts/sbom/openrunic.spdx.json", "every package")
        .with("artifacts/sbom/openrunic.cdx.json", "every package");
    assert!(world.release());
    for (workflow, job) in [
        (IMAGES, "publish"),
        (IMAGES, "attest"),
        (IMAGES, "attach-image-sboms"),
        (LISTS, "publish-release-sboms"),
    ] {
        let (said, told) = world.run(workflow, job, TAG, "2");
        assert!(told.is_some(), "{job}: {said}");
    }
    let image = "ghcr.io/yosemitecrew/openrunic-api@sha256:image-1";
    assert_eq!(
        world.done()[8..],
        [
            "built",
            "pushed",
            &format!("signed for {image}: where it came from"),
            &format!("signed for {image}: target/sbom/openrunic-api-image.spdx.json"),
        ]
    );
    let how = format!("gh attestation verify oci://{image} --repo YosemiteCrew/openrunic");
    assert!(world.0.read("summary").contains(&how));

    // What it looks for is what they have attached. Nobody has made anything for the other tag.
    let (said, _) = world.run(RELEASE, "release", "refs/heads/main", "3");
    assert!(
        said.contains("The image of api-v0.6.0 is published."),
        "{said}"
    );
    assert!(
        said.contains("The lists of api-v0.6.0 are attached."),
        "{said}"
    );
    assert_eq!(
        world.done()[12..],
        [
            "started release-attest.yml --ref web-v0.6.0 -f tag=web-v0.6.0",
            "started supply-chain.yml --ref web-v0.6.0 -f release_tag=web-v0.6.0",
        ]
    );
}

#[test]
fn a_release_only_gets_the_lists_of_its_own_code() {
    let world = World::new()
        .with("artifacts/sbom/openrunic.spdx.json", "every package")
        .with("artifacts/sbom/openrunic.cdx.json", "every package")
        .with("releases/api-v0.6.0/openrunic.spdx.json", "starter 0");
    let (said, told) = world.run(LISTS, "publish-release-sboms", "refs/heads/main", "1");
    assert_eq!(told, None);
    assert!(
        said.contains("Start it from refs/tags/api-v0.6.0."),
        "{said}"
    );
    let list = world.0.read("releases/api-v0.6.0/openrunic.spdx.json");
    assert_eq!(list, "starter 0");
}

/// The files that a release has when nothing is missing.
fn files(component: &str) -> [String; 4] {
    [
        format!("openrunic-{component}-image.spdx.json"),
        format!("openrunic-{component}-image.cdx.json"),
        "openrunic.spdx.json".to_owned(),
        "openrunic.cdx.json".to_owned(),
    ]
}

#[test]
fn a_release_is_made_once_however_often_it_is_started() {
    let world = World::new();
    assert!(world.release());
    let all = [
        "made refs/tags/api-v0.6.0",
        "made refs/tags/web-v0.6.0",
        "published web-v0.6.0",
        "published api-v0.6.0",
        "started release-attest.yml --ref api-v0.6.0 -f tag=api-v0.6.0",
        "started supply-chain.yml --ref api-v0.6.0 -f release_tag=api-v0.6.0",
        "started release-attest.yml --ref web-v0.6.0 -f tag=web-v0.6.0",
        "started supply-chain.yml --ref web-v0.6.0 -f release_tag=web-v0.6.0",
    ];
    assert_eq!(world.done(), all);

    for component in ["api", "web"] {
        let release = format!("releases/{component}-v0.6.0");
        for file in files(component) {
            fs::write(world.0.path().join(&release).join(file), "uploaded 7").unwrap();
        }
    }
    assert!(world.release());
    assert_eq!(world.done(), all);
}

#[test]
fn a_release_that_is_started_again_goes_on_where_something_broke_off() {
    let run = |id: u32, status: &str, event: &str| json!({ "databaseId": id, "status": status, "event": event });
    // Somebody else has a branch that is called like the tag.
    let runs = [
        (
            "release-attest.yml-api-v0.6.0",
            json!([
                run(76, "completed", "pull_request"),
                run(72, "completed", "workflow_dispatch"),
                run(71, "completed", "release"),
            ]),
        ),
        (
            "release-attest.yml-web-v0.6.0",
            json!([run(73, "in_progress", "workflow_dispatch")]),
        ),
        (
            "supply-chain.yml-web-v0.6.0",
            json!([
                run(75, "in_progress", "pull_request"),
                run(74, "completed", "push"),
            ]),
        ),
    ];
    // Whatever has only one of its two files has not finished, whichever of them that is. One whose upload broke
    // off is none, and neither is an empty one.
    let there = [
        ("api-v0.6.0/openrunic-api-image.spdx.json", "uploaded 7"),
        ("api-v0.6.0/openrunic-api-image.cdx.json", "starter 7"),
        ("api-v0.6.0/openrunic.spdx.json", "uploaded 7"),
        ("api-v0.6.0/openrunic.cdx.json", "uploaded 7"),
        ("web-v0.6.0/openrunic-web-image.spdx.json", "uploaded 7"),
        ("web-v0.6.0/openrunic-web-image.cdx.json", "starter 0"),
        ("web-v0.6.0/openrunic.spdx.json", "uploaded 0"),
        ("web-v0.6.0/openrunic.cdx.json", "uploaded 7"),
    ];
    let mut world = World::new();
    for (of, runs) in runs {
        world = world.with(&format!("runs/{of}"), runs.to_string());
    }
    for (file, state) in there {
        world = world.with(&format!("releases/{file}"), state);
    }
    let tags = ["made refs/tags/api-v0.6.0", "made refs/tags/web-v0.6.0"];
    let lists = "started supply-chain.yml --ref web-v0.6.0 -f release_tag=web-v0.6.0";
    assert!(world.release());
    assert_eq!(world.done()[..2], tags);
    assert_eq!(world.done()[2..], ["again 72 --failed", lists]);

    // GitHub runs nothing again after 30 days, and nothing in which nothing has failed.
    let world = world.with("is-over", "");
    assert!(world.release());
    let image = "started release-attest.yml --ref api-v0.6.0 -f tag=api-v0.6.0";
    assert_eq!(world.done()[4..], [image, lists]);
}
