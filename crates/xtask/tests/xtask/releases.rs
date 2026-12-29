//! What becomes of a release when something in it breaks off.
//!
//! The steps are those of the workflows themselves. They run one after the other as GitHub runs them, with scripts in
//! the place of Docker, of the registry and of GitHub. What these know is in the folder that they are in.

use crate::stand_in::{path_with, stand_ins};
use crate::support::Repository;
use saphyr_parser::{Event, Parser};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::process::Command;
use std::{fs, iter};

const IMAGES: &str = include_str!("../../../../.github/workflows/release-attest.yml");
const RELEASE: &str = include_str!("../../../../.github/workflows/release.yml");

const COMMIT: &str = "8e43b693e0b5d3a1f0c2b4d6e8fa0c1b2d3e4f50";
const TAG: &str = "refs/tags/api-v0.6.0";
const WORKFLOW: &str = "release-attest.yml";

/// Docker and the registry. An image is an archive, called `machine` where it was made and `registry` where everybody
/// gets it. Each that is built is another one, and so is every archive that is saved of the same one, because Docker
/// writes into it where the image came from.
const DOCKER: &str = r#"set -eu
here=$(dirname "$0")
name=ghcr.io/yosemitecrew/openrunic-api
case "$*" in
"login ghcr.io --username testina --password-stdin") cat > /dev/null ;;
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
  "$here/image" "$(grep -c built "$here/done")" "$here/machine" ;;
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
const IMAGE: &str = r#"set -eu
made=$(mktemp -d)
mkdir -p "$made/blobs/sha256"
echo "{\"image\":\"$1\"}" > "$made/blobs/sha256/image-$1"
echo "[{\"Config\":\"blobs/sha256/image-$1\"}]" > "$made/manifest.json"
tar -cf "$2" -C "$made" manifest.json blobs
rm -r "$made""#;

const SYFT: &str = r#"set -eu
test "$*" = "scan docker:ghcr.io/yosemitecrew/openrunic-api:api-v0.6.0 -o json"
echo '{"artifacts":[{"type":"apk"},{"type":"rust-crate"}]}'"#;

/// GitHub: who has signed for what, the tags, the releases with their files, and the runs of the other workflows. In
/// the place of a file is the state it is in. One whose upload broke off is not among the files of its release.
const GH: &str = r#"set -eu
here=$(dirname "$0")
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
"release view")
  if ! test -d "$here/releases/$3"; then echo 'release not found' >&2; exit 1; fi
  if test "$#" -gt 3; then
    for file in "$here/releases/$3"/*; do
      if test -e "$file" && test "$(cat "$file")" = uploaded; then jq -n --arg name "${file##*/}" '{$name}'; fi
    done | jq -s '{assets: .}' | jq -r "$7"
  fi ;;
"release create")
  mkdir "$here/releases/$3"
  echo "published $3" >> "$here/done" ;;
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

/// What there is besides the steps, in the folder of the scripts that stand in for it.
struct World(Repository);

impl World {
    fn new() -> Self {
        let programs = [
            ("docker", DOCKER),
            ("gh", GH),
            ("image", IMAGE),
            ("syft", SYFT),
        ];
        let made = stand_ins(&programs);
        for folder in ["signed", "tags", "releases", "runs"] {
            fs::create_dir(made.path().join(folder)).unwrap();
        }
        // What the registry has under a digest is the image and the statement of who built it.
        Self(made).with("there", ".")
    }

    fn with(self, name: &str, contents: impl AsRef<[u8]>) -> Self {
        Self(self.0.with(name, contents))
    }

    /// What was done in it, one after the other.
    fn done(&self) -> Vec<String> {
        let done = fs::read_to_string(self.0.path().join("done")).unwrap_or_default();
        done.lines().map(str::to_owned).collect()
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
        let job = &workflow["jobs"][job];
        let here = self.0.path();
        // Every job has a machine of its own.
        let _ = fs::remove_file(here.join("machine"));
        let _ = fs::remove_dir_all(here.join("work"));
        fs::create_dir(here.join("work")).unwrap();

        let known = [
            ("github.actor", "testina"),
            ("github.event.release.tag_name || inputs.tag", "api-v0.6.0"),
            ("github.ref", reference),
            ("github.repository", "YosemiteCrew/openrunic"),
            ("github.repository_owner", "YosemiteCrew"),
            ("github.sha", COMMIT),
            ("github.token", "made-up"),
            ("inputs.version", "0.6.0"),
        ];
        let mut known: Texts = known
            .map(|(name, is)| (name.to_owned(), is.to_owned()))
            .into();
        let mut variables = all_filled(&workflow["env"], &known);
        variables.extend(all_filled(&job["env"], &known));
        let mut said = String::new();
        for step in job["steps"].as_array().unwrap() {
            if !is_due(&step["if"], &known) {
                continue;
            }
            for (name, value) in &variables {
                known.insert(format!("env.{name}"), value.clone());
            }
            if let Some(action) = step["uses"].as_str() {
                match action.split('@').next().unwrap() {
                    "actions/checkout" | "./.github/actions/install" => {}
                    "actions/attest-build-provenance" => {
                        if here.join("is-not-signing").exists() {
                            return (said, None);
                        }
                        let path = filled(step["with"]["subject-path"].as_str().unwrap(), &known);
                        let file = fs::read(here.join("work").join(path)).unwrap();
                        self.sign(&file, WORKFLOW, reference, COMMIT, run);
                    }
                    other => panic!("nothing stands in for {other}"),
                }
                continue;
            }
            let (outputs, later) = (here.join("outputs"), here.join("later"));
            fs::write(&outputs, "").unwrap();
            fs::write(&later, "").unwrap();
            let ran = Command::new("bash")
                .args(["--noprofile", "--norc", "-eo", "pipefail", "-c"])
                .arg(step["run"].as_str().unwrap())
                .current_dir(here.join("work"))
                .env("PATH", path_with(&self.0))
                .env("GITHUB_REPOSITORY", "YosemiteCrew/openrunic")
                .env("GITHUB_SHA", COMMIT)
                .env("GITHUB_OUTPUT", &outputs)
                .env("GITHUB_ENV", &later)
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
        (said, Some(all_filled(&job["outputs"], &known)))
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
        let made = Command::new(world.0.path().join("image"))
            .arg("7")
            .arg(&there)
            .status();
        assert!(made.unwrap().success());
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
    // One for another machine, one that does not say for which, another in the place of ours, the statement alone,
    // and no answer. The last is what a registry says of an image that has nothing beside it.
    let other = r#"{"OCIManifest":{"config":{"digest":"sha256:other"}}}"#;
    for (there, is_ours) in [
        (
            format!(r#". + [{other} * {{"Descriptor":{{"platform":{{"os":"linux"}}}}}}]"#),
            false,
        ),
        (format!(". + [{other}]"), false),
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
    assert_eq!(world.done(), [""; 0]);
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
            fs::write(world.0.path().join(&release).join(file), "uploaded").unwrap();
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
    // off is none.
    let there = [
        ("api-v0.6.0/openrunic-api-image.spdx.json", "uploaded"),
        ("api-v0.6.0/openrunic-api-image.cdx.json", "starter"),
        ("api-v0.6.0/openrunic.spdx.json", "uploaded"),
        ("api-v0.6.0/openrunic.cdx.json", "uploaded"),
        ("web-v0.6.0/openrunic-web-image.spdx.json", "uploaded"),
        ("web-v0.6.0/openrunic.cdx.json", "uploaded"),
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
