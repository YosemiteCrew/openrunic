//! The image of a release: published once, and signed for before anybody can have it.
//!
//! `.github/workflows/release-attest.yml` takes the steps in here, and says why they come in that order. Between them
//! Docker builds and publishes the image, and an action of GitHub signs for it. What a step is about is in the
//! environment: `TAG` is the tag of the release, `name` sets `COMPONENT` and `IMAGE`, and `DIGEST` is what `digest`
//! found out.

use crate::Failure;
use crate::program::{self, ask, feed, said};
use crate::runner::{self, needed, output, variable};
use std::process::Command;
use std::{fs, io};

const REGISTRY: &str = "ghcr.io";

/// Where the image is taken apart. The workflow signs for what `configuration` puts there.
const FOLDER: &str = "target/image";

/// The task. It is told which step to take.
pub fn run(arguments: &[String]) -> Result<(), Failure> {
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        ["name"] => name(),
        ["sign-in"] => sign_in(),
        ["look"] => look(),
        ["contents"] => contents(),
        ["configuration"] => configuration(),
        ["digest"] => digest(),
        ["verify"] => verify(),
        ["summary"] => summary(),
        _ => Err(Failure::CouldNotRun(
            "it needs one of name, sign-in, look, contents, configuration, digest, verify and summary."
                .to_owned(),
        )),
    }
}

/// The image, under the tag of its release.
fn tagged() -> Result<String, Failure> {
    Ok(format!("{}:{}", needed("IMAGE")?, needed("TAG")?))
}

/// The file with its configuration.
fn configuration_file() -> Result<String, Failure> {
    Ok(format!("{FOLDER}/{}.json", needed("TAG")?))
}

/// What jq reads out of the answer of another program: a text as it is, and anything else as JSON in one line.
fn jq(filter: &str, answer: &[u8]) -> Result<String, Failure> {
    let mut jq = Command::new("jq");
    jq.args(["--raw-output", "--compact-output", filter]);
    let value = feed(&mut jq, answer).map_err(Failure::CouldNotRun)?;
    Ok(String::from_utf8_lossy(&value).trim_end().to_owned())
}

/// Names the image for the steps after this one. The tag begins with the component whose image it is.
fn name() -> Result<(), Failure> {
    let (tag, owner) = (needed("TAG")?, needed("GITHUB_REPOSITORY_OWNER")?);
    let Some((component, _)) = tag.split_once("-v") else {
        return Err(Failure::Found(format!(
            "{tag} is not a tag like api-v0.6.0, so there is no image for it."
        )));
    };
    // The name of the owner has capitals, and the name of an image may not.
    let owner = owner.to_ascii_lowercase();
    variable("COMPONENT", component)?;
    variable(
        "IMAGE",
        &format!("{REGISTRY}/{owner}/openrunic-{component}"),
    )
}

/// Signs Docker in to the registry. It reads the token from its standard input. Its arguments can be read by every
/// program on the machine.
fn sign_in() -> Result<(), Failure> {
    let (actor, token) = (needed("GITHUB_ACTOR")?, needed("GH_TOKEN")?);
    let mut docker = Command::new("docker");
    docker.args(["login", REGISTRY, "--username", &actor, "--password-stdin"]);
    let answer = feed(&mut docker, token.as_bytes()).map_err(Failure::CouldNotRun)?;
    print!("{}", String::from_utf8_lossy(&answer));
    Ok(())
}

/// Looks whether the tag has an image, and fetches it when there is one. Otherwise the tag `is-free`.
///
/// Only the answer that there is no such tag means that it is free. No answer means nothing. This asks for what the tag
/// names and for nothing else: `docker manifest inspect` asks for every part of an image as well, and says of one that
/// is missing what it says of a tag that is.
fn look() -> Result<(), Failure> {
    let image = tagged()?;
    let mut docker = Command::new("docker");
    let answer = ask(docker.args(["buildx", "imagetools", "inspect", "--raw", &image]))?;
    if answer.is_good {
        return program::run(Command::new("docker").args(["pull", "--quiet", &image]));
    }
    let why = answer.said + &answer.complained;
    let why = why.trim();
    if why.contains(&format!("{image}: not found")) {
        return output("is-free", "true");
    }
    Err(Failure::Found(format!(
        "It is not certain that {image} is not there: {why}"
    )))
}

/// Refuses an image that does not say what our program was built from.
///
/// `cargo auditable` writes that into the program. Without it the list of what is in the image would lack everything our
/// program is made of, and nobody could tell.
fn contents() -> Result<(), Failure> {
    let image = tagged()?;
    let mut syft = Command::new("syft");
    let list = said(syft.args(["scan", &format!("docker:{image}"), "-o", "json"]))?;
    let has_a_crate = r#"any(.artifacts[]; .type == "rust-crate")"#;
    if jq(has_a_crate, list.as_bytes())? == "true" {
        return Ok(());
    }
    Err(Failure::Found(format!(
        "{image} does not say which crates our program was built from."
    )))
}

/// Takes the configuration out of the image.
///
/// It names every layer by its hash. So its own hash stands for all there is in the image, is known before the registry
/// has it, and is the same there and on every machine.
fn configuration() -> Result<(), Failure> {
    let could_not = |error: io::Error| Failure::CouldNotRun(format!("{FOLDER}: {error}"));
    fs::create_dir_all(FOLDER).map_err(could_not)?;
    let archive = format!("{FOLDER}/image.tar");
    program::run(Command::new("docker").args(["save", &tagged()?, "--output", &archive]))?;
    let file = |name: &str| {
        let mut tar = Command::new("tar");
        tar.args(["--extract", "--to-stdout", "--file", &archive, "--", name]);
        feed(&mut tar, b"").map_err(Failure::CouldNotRun)
    };
    let name = jq(r#".[0].Config // """#, &file("manifest.json")?)?;
    if name.is_empty() {
        // For tar, no name can stand for every file there is.
        let why = "Docker does not say which file is the configuration.";
        return Err(Failure::CouldNotRun(why.to_owned()));
    }
    fs::write(configuration_file()?, file(&name)?).map_err(could_not)
}

/// Says which image it is, for the jobs after this one: by the digest that it has in this registry, should it have one in
/// another as well.
fn digest() -> Result<(), Failure> {
    let (component, image, tagged) = (needed("COMPONENT")?, needed("IMAGE")?, tagged()?);
    let every = "{{range .RepoDigests}}{{println .}}{{end}}";
    let mut docker = Command::new("docker");
    let digests = said(docker.args(["image", "inspect", &tagged, "--format", every]))?;
    let here = format!("{image}@");
    let digests: Vec<_> = digests
        .lines()
        .filter_map(|digest| digest.strip_prefix(&here))
        .collect();
    let [digest] = digests[..] else {
        return Err(Failure::Found(format!(
            "{tagged} has {} digests in this registry, and not one.",
            digests.len()
        )));
    };
    output("component", &component)?;
    output("image", &image)?;
    output("digest", digest)
}

/// Refuses an image that was under the tag before, unless this workflow has built it from this tag and nothing else is
/// there with it.
fn verify() -> Result<(), Failure> {
    let image = tagged()?;
    let refused = |what: &str, why: Failure| {
        let (Failure::Found(why) | Failure::CouldNotRun(why)) = why;
        println!("{why}");
        Failure::Found(format!(
            "{image} is published already, and it could not be verified that {what}. Nothing was changed. When it \
             says above that somebody did not answer, run this again. Otherwise see RELEASING.md."
        ))
    };
    let run = built_by().map_err(|why| refused("this workflow has built it from this tag", why))?;
    is_alone().map_err(|why| refused("nothing else is there with it", why))?;
    println!("{image} is published already. It was built by {run}.");
    Ok(())
}

/// The run of this workflow that has built the image from this tag. The registry is not asked who has put it there. The
/// signature says which run it was.
fn built_by() -> Result<String, Failure> {
    let (repository, commit) = (needed("GITHUB_REPOSITORY")?, needed("GITHUB_SHA")?);
    let workflow = format!("{repository}/.github/workflows/release-attest.yml");
    let tag = format!("refs/tags/{}", needed("TAG")?);
    let which = ".[0].verificationResult.signature.certificate.runInvocationURI";
    let mut gh = Command::new("gh");
    gh.args(["attestation", "verify", &configuration_file()?]);
    gh.args(["--repo", &repository, "--signer-workflow", &workflow]);
    gh.args(["--source-ref", &tag, "--source-digest", &commit]);
    let run = said(gh.args(["--format", "json", "--jq", which]))?;
    match run.trim() {
        "" => Err(Failure::Found(
            "The signature does not say which run it was.".to_owned(),
        )),
        run => Ok(run.to_owned()),
    }
}

/// What the next job signs is all there is under the digest, and there can be an image for every kind of machine. So
/// the one that was verified has to be the only one. The statement that Docker puts beside it is for a machine called
/// unknown.
fn is_alone() -> Result<(), Failure> {
    let hash = said(Command::new("sha256sum").arg(configuration_file()?))?;
    let hash = hash.split(' ').next().unwrap_or_default();
    let digest = format!("{}@{}", needed("IMAGE")?, needed("DIGEST")?);
    let mut docker = Command::new("docker");
    let there = said(docker.args(["manifest", "inspect", "--verbose", &digest]))?;
    let images = r#"[if type == "array" then .[] else . end
        | select(.Descriptor.platform.os != "unknown")
        | (.OCIManifest // .SchemaV2Manifest).config.digest]"#;
    let images = jq(images, there.as_bytes())?;
    let verified = format!(r#"["sha256:{hash}"]"#);
    if images == verified {
        return Ok(());
    }
    Err(Failure::Found(format!(
        "{digest} is {images}, and only {verified} was verified."
    )))
}

/// Says on the page of the run how to verify the image.
fn summary() -> Result<(), Failure> {
    let (image, digest) = (needed("IMAGE")?, needed("DIGEST")?);
    let repository = needed("GITHUB_REPOSITORY")?;
    runner::summary(&format!(
        "### {image}\n\n\
         Digest: `{digest}`\n\n\
         Before installing it (docs/verifying-releases.md):\n\n\
         ```bash\n\
         gh attestation verify oci://{image}@{digest} --repo {repository}\n\
         ```"
    ))
}
