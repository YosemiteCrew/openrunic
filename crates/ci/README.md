# `openrunic-ci`

What our workflows do besides running checks: they install programs, look at what is promoted, release a version and
publish its images. One task says for the checks of a whole workflow whether every job has succeeded, and one is for the
build of an image, which has to have the licences of what is in it.

```bash
cargo ci                    # lists the tasks
cargo ci <name> [arguments] # runs one
```

A workflow says when something happens, what the job may do and which program does it. Everything else is in here, where
a compiler reads it and a test tries it before it is needed. The checks are in
[`crates/xtask`](../xtask/README.md), and the exit codes are the same: 0 when it is done, 1 when something is wrong,
and 2 when it could not run.

## Why it is a crate of its own

A job that can publish something, or that is given a secret, builds and runs this program and no other of ours. So **it is
made of the standard library**: no package of somebody else is built or run beside that permission. `cargo xtask pipelines`
refuses a dependency in its `Cargo.toml`. For the same reason it is built in every job that needs it, and not taken from a
cache that other jobs write to. That takes a few seconds. So the three jobs that the rules of a branch ask for, each of
which stands for all others of its workflow, get their answer from here as well.

One job is given a secret and runs `xtask`: `forbidden-terms.yml`. It builds the check from what was merged before, and no
step that builds is given the secret. Three others run `xtask` and may write one thing, which is what a scanner has found.
And the images of a release are built with all their packages in the job that publishes them. `docker build` does that in
containers of its own, and gives them no token.

What it needs of other programs it starts: `git`, `gh`, `docker`, `curl`, `tar` and `sha256sum`, all of which every runner
of GitHub has, `gitleaks` and `syft`, which it has installed itself before, and for the licences the `cargo` and the
`rustc` that have just compiled the programs. It has no reader for JSON, so an answer is asked for with `gh --jq`, or goes
through `jq`.

- **A value is never an argument of a program when it is a secret.** It goes there through the environment or on standard
  input, because any program on the machine can read the arguments of another.
- **What comes from outside is a value and nothing that is run**: the name of a branch, a tag, an answer.
- **What GitHub is told goes through `runner.rs`**: the results of a step, the page of a run and the annotations.

## The tasks

| Task                                            | Is called by                                                      | Refuses                                                                        |
| ----------------------------------------------- | ----------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| `results [--may-be-left-out <job>]...`          | the last job of `ci.yaml`, `storybook.yml` and `supply-chain.yml` | a job that failed, was cancelled or was left out and is not named              |
| `install <program>...`                          | whatever needs a program that the runner does not have            | a name that is not on its list, and a file with another sum than the one there |
| `gitleaks <from> <to>`                          | `secret-scan.yml`, for every commit in between                    | a secret, and a commit that Git does not have                                  |
| `promotion source`                              | `promotion-guard.yaml`, on a pull request into `main`             | one that comes from anywhere but `dev`                                         |
| `promotion drift`                               | the same                                                          | one while `main` has a change that `dev` lacks                                 |
| `release <step> [<version>]`                    | `release.yml`, one step after the other                           | a version that cannot be released, and to do anything twice                    |
| `from-tag <tag>`                                | whatever publishes something for a tag                            | a run that was not started from it                                             |
| `image <step>`                                  | `release-attest.yml`, one step after the other                    | to publish an image again, or one that nobody has signed for                   |
| `traffic ask <folder>`, `traffic keep <folder>` | `traffic.yml`, the first and the last job                         | an answer of GitHub without a list of days                                     |
| `notices <file> <package>...`                   | both Dockerfiles                                                  | a package that brings no licence                                               |

A job that may be left out is named. `results` takes no pattern, so a job that is added later has to succeed until somebody
names it. A name that nothing waits for is an error, and a misspelt one shows on the first run.

A new program for `install` is a line in `install.rs`, with the address of its file and the sum that its project has
published. A new version changes both.

## The licences in an image

Our programs are compiled from packages that other people wrote, and nearly every licence of theirs asks that its text goes
along with a copy. `notices` writes all of these texts into one file. Both Dockerfiles have it do that right after the
programs are compiled, and every image has the result as `/usr/share/doc/openrunic/PACKAGE-LICENCES.txt`:

```bash
cargo ci notices <file> <package>[@<target>]...
```

- **Only what is linked counts**, so it asks `cargo tree`. `Cargo.lock` also names what builds and tests our programs, and
  no licence at all.
- **Which packages are linked depends on what a program is built for.** Without a target that is the computer this runs
  on. To see on a Mac what is in an image, ask for `openrunic-api@x86_64-unknown-linux-musl`.
- **Nothing is passed over.** A package without a text, or from somewhere else than crates.io, ends the build, and the
  message says what to do about it.

[`licences/`](licences) has the texts of what does not bring its own, copied word for word:

- `maud.txt` and `maud_macros.txt` are for two packages that were published without their texts. They are `LICENSE-MIT`
  and `LICENSE-APACHE` of <https://github.com/lambda-fairy/maud>, at `v0.28.0`.
- `compiler_builtins.txt` is for the part of Rust's library that calculates what a processor cannot. It is `LICENSE.txt`
  and `libm/LICENSE.txt` in `library/compiler-builtins` of <https://github.com/rust-lang/rust>, at `1.101.0`.
- `musl.txt` is for the C library, which Rust brings and links into a static program. It is `COPYRIGHT` of
  <https://musl.libc.org>, at `v1.2.5`.

A text is refused as soon as nothing needs it any more. Nobody notices when one gets old, so look at it when what it is for
gets a new version. A test fails when the library of Rust has a part that nobody has looked at.

## How it is tested

Every test in `tests/ci/` starts the finished program, as a step does, with programs of the test's own in the place of
Docker, GitHub and whatever else is outside.

A release cannot be tried before there is one, and by then it is too late to find out what becomes of one that breaks
off. So `releases.rs` reads the workflows, and runs the steps that make a release and publish its images one after the
other, as GitHub does. They need `bash`, `tar`, `sha256sum` and [`jq`](https://jqlang.org), as in a workflow. No action
is run there. The test does what the steps after it need of it: a program is installed, a file is signed for, a list is
handed over. `release.rs`, `image.rs` and `from_tag.rs` take each step by itself, with all that can go wrong in it.
