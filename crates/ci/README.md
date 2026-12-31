# `openrunic-ci`

What our workflows do besides running checks: they install programs, look at what is promoted, release a version and
publish its images. One task is for the build of an image, which has to have the licences of what is in it.

```bash
cargo ci                    # lists the tasks
cargo ci <name> [arguments] # runs one
```

A workflow says when something happens, what the job may do and which program does it. Everything else is in here, where
a compiler reads it and a test tries it before it is needed. The checks are in
[`crates/xtask`](../xtask/README.md), and the exit codes are the same: 0 when it is done, 1 when something is wrong,
and 2 when it could not run.

## Why it is a crate of its own

A job that may write something, or that holds a secret, builds and runs this program and no other of ours. So **it is made
of the standard library**: no package of somebody else is built or run beside that permission. `cargo xtask pipelines`
refuses a dependency in its `Cargo.toml`. For the same reason it is built in every job that needs it, and not taken from a
cache that other jobs write to. That takes a few seconds.

What it needs of other programs it starts: `git`, `gh`, `docker`, `curl`, `tar` and `sha256sum`, all of which every runner
of GitHub has, and for the licences the `cargo` and the `rustc` that have just compiled the programs. It has no reader for
JSON, so an answer is asked for with `gh --jq`, or goes through `jq`.

- **A value is never an argument of a program when it is a secret.** It goes there through the environment or on standard
  input, because any program on the machine can read the arguments of another.
- **What comes from outside is a value and nothing that is run**: the name of a branch, a tag, an answer.
- **What GitHub is told goes through `runner.rs`**: the results of a step, the page of a run and the annotations.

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
