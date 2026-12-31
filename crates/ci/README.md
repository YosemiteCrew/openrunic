# `openrunic-ci`

What our workflows do besides running checks: they install programs, look at what is promoted, release a version and
publish its images.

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
of GitHub has. It has no reader for JSON, so an answer is asked for with `gh --jq`, or goes through `jq`.

- **A value is never an argument of a program when it is a secret.** It goes there through the environment or on standard
  input, because any program on the machine can read the arguments of another.
- **What comes from outside is a value and nothing that is run**: the name of a branch, a tag, an answer.
- **What GitHub is told goes through `runner.rs`**: the results of a step, the page of a run and the annotations.
