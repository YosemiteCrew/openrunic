# `openrunic-xtask`

The checks and chores this repository runs on itself: from the Git hooks, in CI and by hand.

```bash
cargo xtask                    # lists them
cargo xtask <name> [arguments] # runs one
```

The exit code is 0 when everything is in order, 1 when the task found something, and 2 when it could not run. The last two
are kept apart because a check that could not run has not found the repository clean.

Each task is a function in the library with a line in `TASKS`. To add one, write the module, the line and the tests.

## The checks over the repository's own text

| Task                                        | Reads                                                                   | Refuses                                                         |
| ------------------------------------------- | ----------------------------------------------------------------------- | --------------------------------------------------------------- |
| `phi [--json] [<file>...]`                  | every tracked file as it is on the disk, or the named ones              | what looks like the details of a real person                    |
| `secrets [--tracked \| <path>...]`          | the working tree, what Git tracks, or the named files and folders       | a key, a token, a password in an address, and any `.env`        |
| `forbidden-terms selftest --min-corpus <n>` | two secrets: a list of names, and lines that it has to catch            | a list that misses one of them, or catches too much             |
| `forbidden-terms scan --dir <directory>`    | what a pull request brings in, one file for each surface                | a name on the list, and a commit that credits an assistant      |
| `format [--check] [<file>...]`              | every Markdown, YAML, JSON and CSS file, or the named ones              | nothing. It lays them out, or with `--check` says which are not |
| `css [<file>...]`                           | every stylesheet, or the named ones                                     | what a browser drops, a raw colour, an exception nothing needs  |
| `empty-files`                               | the last commit                                                         | a file with nothing in it                                       |
| `version-claims`                            | the documents GitHub serves from the default branch, as they are staged | one that names a version                                        |
| `exceptions [--today=YYYY-MM-DD]`           | `.grype.yaml`, `.trivyignore`, `deny.toml`, and every tracked text file | an undated or overdue entry, and a line that mutes a scanner    |

- **What could not be read is not clean.** A document that was renamed, a secret that was cut short, an entry that is
  written in a way the check does not know: each is refused, and none is passed over.
- **A finding does not say what was found**, because everybody can read the log. `phi` shows no more than the two ends of
  a value, and `secrets` and `forbidden-terms` only where it is.
- **`phi` judges a value and not its shape.** Invented data belongs here, so every rule asks whether the value could be
  somebody's. The answer to a finding is another value: a reserved domain, a number that is never issued, a name like
  Testina Patientsson. What is exempt is one domain or one number, with its reason next to it.
- **`secrets` goes by what a key or a token looks like, and by the name of a file with settings.** A password looks like
  nothing in particular, so `.env`, `.env.production` and the like are refused for their name, and only `.env.example` is
  not. A working tree may hold them. It is read without `.env`, and without the folders of what was installed or built.
- **No comment silences `secrets`.** A test puts what it needs together when it runs. Another service is a line in
  `SECRETS`, and what stands in examples is one in `EXAMPLES`.
- **The list of names is not in this repository.** `selftest` comes before every scan, because with a list that was cut
  short nothing would be found. The list is plain words with a `|` between them, so that each can be counted and tried by
  itself.
- **`forbidden-terms-allowed-prose.txt` is what the list of names has to leave alone.** A test looks for every line of it
  in another file, because a sentence that somebody invents for it proves nothing.
- **`format` changes how a document is written, and never what it says.** It reads the document again before and after.
  When the two are not the same, the file stays as it is, and the finding says what would have become of it. The
  libraries that do the work make such mistakes with documents that are written in an unusual way.
- **What `format` prefers is in `format.rs`**, in one function for each language. `.editorconfig` says the same to an
  editor. A file that a program writes is left to that program.
- **`css` knows what each property takes.** That is in `css/language.txt`, and a property or a word that browsers have
  since learned is one line in there. Its head says how to read it.
- **A colour is written down in a custom property and nowhere else**, be it in hex digits or with a function such as
  `rgb()`. The token files consist of those, so a new colour is a new token. A name such as `red` is refused even there. A
  function may stand anywhere when it takes its colour from a `var()`, as in `rgb(from var(--ink) r g b / 50%)`. So may
  `currentColor`, `transparent` and the colours of the system. A picture that is written out in an address can have a
  colour in it that is not found.
- **An exception in a stylesheet is for the next line**, and reads `/* css-allow-next-line <rule> -- <reason> */`, with
  commas between several rules. The reason has at least one word. Any other comment that tries to switch a rule off is a
  finding itself. So is one for Stylelint, which many people know and which does nothing here, and one for a rule that
  nothing on that line goes against, as when its name is misspelt.
- **An accepted finding is current until its day is over.** The comment above it gives a reason, an owner and
  `Re-review by: YYYY-MM-DD`, and speaks for the entries right below it as long as nothing else is between them. Only the
  date is checked. A scanner that brings a list of its own gets an entry in `SOURCES`.
- **What a scanner accepts is on its list, and not beside the finding.** The words in `LOOK_AWAY` mute a scanner, and each
  is refused in every text file, because nobody would come across it again. A document can name one in backticks, on a line
  that has no `#`, `//`, `--` or `/*` before it. `nosec` is another matter. In Rust code it is an entry, with its date in
  the comment above it.

## The tasks that ask a service or make something

| Task                                                             | Runs                              | Needs                       |
| ---------------------------------------------------------------- | --------------------------------- | --------------------------- |
| `advisories [--offline] [--json]`                                | on every pull request, and weekly | `GITHUB_TOKEN`              |
| `aikido-coverage <owner/repo> <sha>`                             | on every pull request             | `GITHUB_TOKEN`              |
| `sonar-thresholds <commit> <pull request or ''> <project>...`    | after a scan                      | nothing                     |
| `compose --tracked \| <file>... [--fail-on <severity>] [--json]` | on every pull request             | nothing                     |
| `fold-traffic`                                                   | once a day                        | `CLONES_JSON`, `VIEWS_JSON` |
| `roadmap [--check]`                                              | after a change to what it counts  | nothing                     |

- **What did not answer is not clean.** A register that cannot be reached, an analysis that is still under way and a
  setting in a Compose file that cannot be read are never a pass.
- **Requests go through the `curl` program.** These tasks are built again in most jobs, and a TLS library would take longer
  to build than they take to run. `curl.rs` is the only place that starts it. A token goes to it on its standard input,
  and the configuration file of whoever runs it is left out.
- **Files are read as Git has them** by `advisories`, through `blobs.rs`. A file that is only lying in the folder says
  nothing about the repository.
- **`compose` reads the files itself**, with `yaml.rs`, as Docker Compose does when nobody has set a variable. It refuses
  whatever it cannot be certain of: what YAML can say and nobody here needs, a setting that it does not know, and
  `extends` and `include`, which bring in settings from somewhere else.
  [docs/security-gates.md](../../docs/security-gates.md#infrastructure-misconfiguration) says what each rule finds, and
  what none of them sees.
- **`sonar-thresholds` asks which commit was analysed before it reads the numbers.** Sonar gives those of the last analysis
  there was. After a scan that came to nothing they would be the numbers of the commit before, and would pass. The
  numbers of a public project are public, so it needs no token and runs in a job without one.
- **`fold-traffic` replaces a day and never adds to it.** Two snapshots have most of their days in common.
- **`roadmap` lays its tables out like `format` does**, so that the two agree about the page. The functions under
  `Where the other figures are kept` are the only ones that know which files the figures come from.
- **`roadmap` draws the feature map too.** `feature_map.rs` takes the capability map and the page of what is planned, and
  refuses a row that it could not show: one that is for no pillar, or a plan that nothing describes.
- **A placeholder that nothing names any more is a finding.** `PLACEHOLDERS` in `advisories.rs` says which documents
  name an identifier that is made up.

## Commits and hooks

| Task                                                  | Runs                                       | Asks                                                     |
| ----------------------------------------------------- | ------------------------------------------ | -------------------------------------------------------- |
| `commit-message <file>`                               | before every commit                        | that the message reads `type(scope): subject`            |
| `commit-message --from <commit> --to <commit>`        | on every pull request                      | the same of each commit in it                            |
| `commit-message --pull-request <owner/repo> <number>` | on every pull request, with `GITHUB_TOKEN` | the same of its title, which has to have a scope as well |
| `staged-files`                                        | before every commit                        | that nothing staged is a secret, and formats it          |
| `hooks`                                               | by hand, once in every clone               | Git to run what is in `hooks/`                           |
| `hook <file> [<what Git says>...]`                    | whenever Git runs one of `hooks/`          | what this hook is for                                    |

- **`cargo xtask hooks` comes right after cloning.** Git runs no hook that a repository brings until somebody in the clone
  tells it to, and nothing does that by itself. It is one setting, `core.hooksPath`, for all worktrees of the clone, and
  each runs the hooks it has checked out. Hooks that somebody chose stay, and it says how to have both.
- **`.husky/` is for clones from before 0.6.0.** Git looks for the hooks there until somebody has run
  `cargo xtask hooks`, and without these files it would run none and say nothing. Each hands over to the one of the same
  name in `hooks/`. The folder goes with the release after 0.6.0.
- **The types and the scopes are in `commit_message.rs`**, once for all three. What a program wrote is excused: a merge, a
  revert, a fixup, a release that is only a version. A title never is, because a person can edit it.
- **`staged-files` goes by what is staged and not by what is on the disk.** Whoever stages half of what they did to a file
  commits that half, formatted, and still has the other half as it was. Where the two are on the same line or next to each
  other, or somebody saved the file in the meantime, the one on the disk is left alone and named. Nothing is touched until
  everything is known to be in order.
- **A push asks Clippy for what `verify` asks it.** A test compares the two, or a push that went well could fail in CI.
- **A hook that does not find `cargo` stops what was going on.** It also looks where rustup puts it, because a graphical
  client often starts without that folder on its path.

## What the steps of a workflow are made of

A step calls a program and decides nothing. What there is to decide is in one of these tasks, where a test can try it.

| Task                                           | Runs                                                   | Refuses                                                                                            |
| ---------------------------------------------- | ------------------------------------------------------ | -------------------------------------------------------------------------------------------------- |
| `images`                                       | before the images are scanned                          | a repository without a Dockerfile. It writes the output `images`, with a job for each              |
| `image-contents <list from syft> <Dockerfile>` | for every image                                        | one that does not say which packages our program was built from                                    |
| `packages-listed <SPDX file>`                  | after a list of the packages was made                  | a list that lacks a package of `Cargo.lock`                                                        |
| `infrastructure`                               | with `trivy`, and a folder in `RUNNER_TEMP`            | what Trivy finds, and a Dockerfile that it has passed over                                         |
| `workflow-audit`                               | with `zizmor`, after the step that fails for a finding | nothing that it finds. It writes the report, and puts on the page of the run what was accepted too |
| `sonar-settings`                               | before anything is scanned                             | a setting that is not on its list, because some start a program                                    |
| `migration-notes [<commit>]`                   | on every pull request                                  | nothing that it finds. It points out what a new migration does to the data                         |
| `each <pathspec>... -- <program> [arguments]`  | for a program that is to look at every file of a kind  | what the program refuses, and that no file fits                                                    |
| `within <minutes> <document> -- <command>`     | around the installation and the restore                | a command that took longer than the document promises                                              |
| `drill <name>`                                 | on a runner, step by step as an operator does it       | whatever did not end as it should. Without a name it lists them                                    |

- **A check that was given nothing has found nothing.** So `each` and `images` refuse when no file fits, and `infrastructure`
  compares what Trivy says it has read with the Dockerfiles that there are.
- **A drill runs on a runner and nowhere else.** Whoever wants to see a database come back has to lose it first. Without
  `GITHUB_ACTIONS` it refuses to start.
- **A restore has to end with one number.** 0 says that this release can go on with the backup, and 3 that the backup lacks
  a migration of this release. Every other one ends the drill and is named.
- **`within` names the document.** Whoever makes the installation slower learns which promise no longer holds.
- **`packages-listed` reads `Cargo.lock` as cargo lays it out**, and no other way. cargo builds from a lock file in any
  layout, with `--locked` as well, and leaves it as it is. A package that somebody has written in another way would not be
  seen, and nobody would hear that it is not on the list. `cargo check` writes the file again.
- **What publishes something, or is given a secret, is not here** but in [`crates/ci`](../ci/README.md), which needs no
  package of anybody else. `forbidden-terms` is the one exception: it is built from what was merged before, and no step
  that builds is given the secret.

## The gates as a whole

| Task                    | Needs                                       | Holds                                                                                                                       |
| ----------------------- | ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `verify`                | a Postgres, and what the tests start        | a change to every gate that needs no scanner, browser or internet                                                           |
| `pipelines`             | nothing                                     | `verify` to what CI asks of every pull request, the workflows to each other, and every task to somebody who calls it        |
| `only-rust`             | nothing                                     | every file to a kind that is written down, and every step to calling programs that are on its list                          |
| `coverage`              | the same Postgres, `cargo-llvm-cov`, Chrome | every crate by itself to 95% of its lines, functions and regions                                                            |
| `migrations [<commit>]` | the history                                 | every migration that was merged to what it said, and every one there is to its line in the list of what a database is given |
| `gallery`               | nothing                                     | every component of the design system to an example of it                                                                    |

- **A gate of CI is in `verify`, or `verify` says why it is not.** `STEPS` and `LEFT_OUT` are the two lists, and what is on
  neither is refused by `pipelines`. That goes for a new task as well as for a command that a workflow gains. Another
  program, or an action, needs its reason in `only_rust.rs`, and `only-rust` refuses it until then.
- **`only-rust` goes by lists, and every entry has its reason**: the kinds of files that there are, the programs that a step
  may call, and the actions of others. What is on none of them is refused, and so is an entry that nothing needs any more.
  One step may be shell, with exactly the commands that are written down. It makes sure that no toolchain is left beside
  the scanner that holds a token. What a Dockerfile runs is not looked at, nor a script in the text of a program.
- **Both read a workflow as YAML and its commands as Bash does**, in `workflows.rs` and in whatever form somebody has
  written them. What they cannot read is a finding.
- **`pipelines` finds what lets a gate off**: a job or a step that may fail without anybody hearing of it, a condition that
  never changes, and a step of `verify` that not every pull request into `dev` is asked for.
- **A job that stands for others only asks `ci results`** what became of them. Those that it may let be left out are in
  `pipelines.rs`, each with the reason.
- **`verify` never passes over a gate because a program is missing.** It would be green because it could not look. So what
  needs a scanner, a browser or the internet is not in it. `docs/quality-gates.md` has the commands for that, and the
  list of the programs that the tests start. A test that misses one of them fails.
- **`coverage` never rounds up**, and a source file that the report leaves out is a finding. No test was built with it, so
  no number would ever show it. So is a test between the lines it tests, which would count as code that is covered, and a
  file with tests that nothing builds. A project that Sonar looks at needs a line in the report as well, because the job
  that hands the report over does not look into it.
- **What runs in a browser counts like everything else.** `coverage` names a folder in `OPENRUNIC_CLIENT_COUNTS`, and the
  tests of [`crates/client-files`](../client-files/README.md) write down there what their pages have counted. The tools of
  the toolchain make the second report from that. When no page has written anything, `coverage` could not run.
- **`migrations` goes by the name of a migration and by what it says**, and not by the folder it is in. It compares with the
  commit it is given, and by itself with where the branch left `origin/dev`.
- **The list of what a database is given has one line for each migration**, exactly `migration!("<name>"),`, in
  `crates/database/src/migrate.rs`. A name in a comment does not count. Apart from comments with `//`, anything else
  between the first line of the list and its last is refused.

## How it is tested

`tests/xtask/` makes a small repository for each test and runs the check over it. Whatever asks or waits takes that as an
argument, so a test gives the answers itself and none waits as long as the task would. What shows only from the outside
is tested with the finished program: against a server on the same machine (`server.rs`), or with a program of the test's
own first on the path (`stand_in.rs`). The hooks are tried by committing and pushing in a repository that runs them.

What `phi`, `secrets` and `exceptions` look for may not stand in their own tests either. A value that would be taken for
real has a `~` in it there, which is taken out before the check sees it.
