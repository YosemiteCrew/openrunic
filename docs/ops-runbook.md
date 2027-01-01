# Ops runbook

For openrunic maintainers. The operator-facing guide is
[docs/self-hosting.md](./self-hosting.md); this is the layer underneath it -
how the machinery works, why it is shaped the way it is, and what to do when a
drill goes red.

---

## The shape of the self-host stack

Four services, one of which exits on purpose.

```
postgres ──healthy──▶ migrate ──completed──▶ api ──healthy──▶ web
    (named volume)     (runs once)          (:4000)          (:3000)
```

`migrate` is the interesting one. It is a separate container built from a
separate target of the same Dockerfile, and the API and web containers are gated
on it exiting zero (`service_completed_successfully`). Two consequences worth
keeping:

- **An application container can never come up against a schema older than
  itself.** The gate is structural, not a startup check somebody has to
  remember to write.
- **What can change the tables is not in the serving image.** `migrate` connects
  as their owner. Nothing with those rights belongs in a long-lived process
  holding patient data.

`migrate` is idempotent: it waits for a real query to succeed, applies pending
migrations, gives the role of the API its rights, and seeds **only into a
database with no organisations in it**.
`docker compose up` is something operators run many times against the same
volume, and it must not fail the second time.

**There is one `api` container for an installation, and never two.** A second one
would know nothing of what the first has in its memory: what the assistant has
cost so far, which of its changes wait for a person, the exports that other
programs have asked for, and who is busy with which record. The last of these
keeps two people from sending one prescription twice.

### Image sizes and why they are what they are

| Image               | Size  | Notes                                                         |
| ------------------- | ----- | ------------------------------------------------------------- |
| `openrunic-api`     | 81 MB | the server and what `docker compose exec` needs to ask it     |
| `openrunic-web`     | 48 MB | the staff app, with its stylesheet, fonts and browser program |
| `openrunic-migrate` | 15 MB | one program with every migration in it, and nothing around it |

Measured on arm64. Each program is linked statically and brings along what it
needs, so there is no language runtime to patch and no package to prune. The
licences of all that is in an image are in its folder `/usr/share/doc/openrunic`.
`crates/api/Dockerfile` has two targets, `runtime` and `migrate`, and
`crates/web/Dockerfile` has one.

Almost all of the build is one `cargo build --release` for all three programs,
because they share most of their crates. Both Dockerfiles begin with the same
instructions, word for word. So Docker follows them once and finds them done for
the other images, with BuildKit and without. A test fails when the two files no
longer begin in the same way.

Nothing is decided at build time. Every setting is read when a container starts,
so a changed `.env` needs `docker compose up -d` and no new image.

### No BuildKit

Nothing in either Dockerfile uses BuildKit-only syntax - no `RUN --mount`, no
`COPY --link`, no heredocs. Self-hosters run whatever Docker their distribution
shipped, and a build that needs `buildx` is a support ticket on day one.

For the same reason `cargo ops` probes for Compose rather than assuming it: it
tries `docker compose`, falls back to `docker-compose`, and reports both missing
with install instructions. A host can have the plugin directory present with a
dangling symlink in it - an uninstalled Docker Desktop leaves exactly that,
making `docker compose` report "unknown command" while `docker-compose` works
perfectly.

---

## The migration-safety linter

`crates/ops/src/migrations`. Run it with `cargo ops lint-migrations`.

It replays the whole migration history into a small in-memory schema model, in
the order `migrate` will apply them, and then reports statements that
destroy data or break a version that is currently running.

Replaying the history is what makes it useful rather than noisy. A single
`ALTER COLUMN ... TYPE` statement only carries the destination type, so
narrowing cannot be detected from it alone; the model knows what the column used
to be. The same model knows which tables this migration created, so `NOT NULL`
on a brand-new table is silent while the same statement against an existing
table is reported.

| Rule                       | Fires on                                                                                                  |
| -------------------------- | --------------------------------------------------------------------------------------------------------- |
| `drop-table`               | `DROP TABLE` for a table an earlier migration created                                                     |
| `drop-column`              | `ALTER TABLE ... DROP COLUMN` on a pre-existing table                                                     |
| `not-null-without-default` | a `NOT NULL` column added with no default, or `SET NOT NULL` on a column with no default to backfill from |
| `type-narrowing`           | a type change that is not provably a widening                                                             |
| `rename`                   | any `RENAME`, which breaks a running older version instantly                                              |

Widening is a real lattice, not a string comparison: the integer and float
ladders, string length growth, dropping a bound entirely, and numeric precision
where **the integral part must survive too** - `NUMERIC(10,2)` to
`NUMERIC(11,4)` grows the precision and loses a digit before the decimal point,
so it is reported.

A type that the linter does not know is reported. A false positive costs a
reviewer thirty seconds; a false negative costs a restore. A statement that it
does not know is not: `TRUNCATE`, `DELETE` and what is inside a function or a
`DO` block are for a person to read.

**It does not block.** Findings are annotations on the diff. The expand half of
an expand/contract pair is legitimate and necessary; what must not happen is it
shipping without anyone noticing. `--strict` makes findings fail, for a branch
that wants the harder rule.

### When the linter flags your migration

Ask whether the destructive half can wait a release.

- Removing a column: ship the release that stops writing it, let it run
  everywhere, drop it next release.
- Making a column `NOT NULL`: add a `DEFAULT` and backfill in one release, add
  the constraint in the next.
- Changing a type: add a new column, backfill, switch readers, drop the old one
  later.
- Renaming: add the new name, write both, migrate readers, remove the old one.

If it genuinely cannot wait, that is a maintenance-window release. Say so in the
release notes, because `cargo ops upgrade` will refuse the live path and the
operator needs to have been warned before they meet that message.

---

## Backup and restore

`cargo ops backup` writes a `pg_dump --format=custom` archive and a manifest
beside it. The manifest is the point: exact row counts per table (via
`query_to_xml`, not the planner's `n_live_tup` estimate), the applied migration
list, the archive's SHA-256, and a per-table digest of one patient's entire
chart.

That last one is what separates "the restore ran" from "the chart is the chart".
Row counts prove the right _number_ of rows came back. The digest hashes the
full text form of every row referencing the sample patient, across every table
with a `patientId` column, so a single shifted timestamp or altered character
changes it.

The counts and the dump are of one moment. A transaction holds on to it and
`pg_dump` is given the same one, so nobody has to stop working for a backup, and
a good one is not called a bad one for a row that came in between.

`cargo ops verify-backup` restores into a scratch database - never the live one -
and compares all of it. Run it after every backup. In CI it is a required leg. A
backup that passes gets a file ending in `.verified` beside it. An upgrade asks for
that file and compares the archive with its manifest again, because a copy can have
been cut short since. `cargo ops backup` never deletes the newest backup that has the
file and is still whole. A later check that fails or breaks off at the backup takes the
file away: until one passes, nobody knows whether this backup can be restored. A disk or a
server that does not answer just then says nothing about the backup, so then the file stays.

`cargo ops restore --yes` restores beside the live database too, and only when all
of it is there do the two change places, in one transaction. Until then nobody
notices, and a restore that breaks off has changed nothing. The database that was
live before stays under a name such as `openrunic_replaced_20270104_213000` until
somebody drops it.

### Restore drill

**This deletes the live database**, to see whether the backup alone is enough. So it is for an
installation that nobody works with.

```bash
cargo ops backup &&
  cargo ops verify-backup &&
  docker compose exec -T postgres psql -U openrunic -d postgres \
    -v ON_ERROR_STOP=1 -c 'DROP DATABASE openrunic WITH (FORCE);' &&
  cargo ops restore --yes && docker compose restart api
```

The `&&` ends it at the first step that fails, also when the whole block is pasted. Without a
backup that has just been verified nothing is deleted.

The target is fifteen minutes end to end. CI holds `cargo ops verify-backup` to it.

On every change CI does this drill, signs in to the staff app and reads patients and
payments. Then it does so twice more. Once it goes back from a release that has taken
something away, as [RELEASING.md](../RELEASING.md#rolling-back-a-release) says, and once
it restores what an earlier release has left and upgrades that to this one.

A backup holds no rights of the role that the API connects as, so every restore
gives them in the database it has made. It runs the `migrate` image with the
command `grant`, which does what `migrate` does at its end and applies nothing.
It builds that image from what is checked out, before it touches any database, and calls it
`openrunic-migrate:restore`. The stack goes on starting with its own, so a release that was
checked out and not installed yet does not get into the database with the next `docker compose up`. That
is quick as long as Docker has the layers of the last build. When they are gone, as
after `docker builder prune` or on a new machine, it needs the internet and takes as
long as an installation, so keep them if fifteen minutes count.
So the backup of an earlier release stays what that release can use. Which of the
two releases to go on with is for the operator to say, and the restore says how. So
that a script does not take it for a practice this release can use, it ends with 3 when
the backup lacks a migration of this release, and with 4 when it has one that this
release does not know.

### The files behind documents

**A backup has the record of a document and not its file.** openrunic keeps where
the file is, its checksum and its size. The file itself stays in the storage of
the practice and never passes through here. The manifest says so explicitly in an
empty `objectStores` array rather than by omission.

Back up that storage in the same pass. A restore that brings back charts whose
attachments are gone is worse than an obvious failure, because it looks like it
worked.

---

## Upgrades

The plan is made in `crates/ops/src/upgrade.rs`, from what the database says and
before anything is done, so it can be tested without a cluster. Pending
migrations that are all additive need no window: migrations first, while the old
version goes on serving, and containers second. There is one container of each
program, so for as long as it takes to replace them the pages say that openrunic
cannot be reached. Any pending destructive migration forces the maintenance-window
path.

A destructive migration that has **already been applied** does not force a
window. Its risk is spent; holding a later upgrade for it would be superstition.

Migrations run before containers are replaced. If they fail, no container has been
swapped, and those before the one that failed stay in the database. The version that is
running goes on serving, unless somebody has stopped it for a maintenance window. New
containers that do not become healthy have already taken the place of the previous
ones. RELEASING.md has the way back from there.

The API is replaced first, and the pages once it is healthy. For that moment the pages of
the version before may still ask the new API. What they get and do not know they leave
out. What they send and the API does not take any more is refused, and nothing of it is
recorded: whoever reads that on a page loads it again after the upgrade. Both programs are
of one version otherwise, after an upgrade and after going back, and pages that stay ahead
of their API are not supported.

A setting that the new containers cannot start without is found before that, by the
`settings` check. `cargo ops setup` makes a value for it, except for a password that
the database knows. For that one it says what to do, and starts nothing.

### What each flag does

`cargo ops upgrade` on its own is a **dry run**. It runs every pre-flight check,
prints the plan, prints anything that failed, applies nothing and exits 0. That
is the whole contract, and it holds no matter what the checks said: the command
an operator reaches for when they are unsure has to be the one that cannot do
anything.

`--apply` is the only flag that applies an upgrade. A failed check stops an
`--apply` run before the first migration; `--apply --force` is the deliberate
override and is recorded in the output as such. `--force` on its own changes
nothing, because a run without `--apply` is still a dry run.

One thing cannot be overridden: a destructive plan on a database with rows in it,
without a whole and verified backup of the last day. Such a plan needs `--force` in
any case, so the word cannot also mean that somebody does without a backup.

`crates/ops/tests/ops/upgrade.rs` has all of these, including the case where the
checks failed and the operator did not ask to apply.

### When the plan is destructive

`path: maintenance-window` means at least one pending migration removes or
narrows something the running version still reads. There is no ordering of this
upgrade that keeps serving through it, so the window is not a preference.

```bash
docker compose stop web api &&
  cargo ops backup &&
  cargo ops verify-backup &&
  cargo ops upgrade --apply --force
```

Traffic stops before the backup is taken. What somebody writes after a backup is
not in it, and would be lost to whoever has to go back. The `&&` ends it at the
first step that fails, also when the whole block is pasted.

The last step needs `--force` because the `migration safety` check fails for exactly
this plan, and it keeps failing once the containers are stopped: stopping them
is what makes the window safe, not what makes the migration additive. The check
is reporting the SQL, not the traffic. When it is done, the new containers are up.

**If the backup or its proof fails**, or the last step says that nothing has been applied,
nothing has been changed. `docker compose start api web` brings back the version that was
running.

**If the migrations fail**, the containers are already down, so nothing is serving a
half-migrated schema. The command looks into the database and says which of two it is. When
nothing has been taken away yet, for example because the image could not be built, check the
version before out and run `docker compose up --detach --build`. `docker compose start` does
not bring it back, because it begins with the step that failed. Otherwise go back as
[RELEASING.md](../RELEASING.md#rolling-back-a-release) says. Take the failure to the release
notes before trying again.

An upgrade builds the image for its migrations as `openrunic-migrate:upgrade`, whatever the
plan is. Until they are applied, the stack goes on starting with the one of the version before.

Do this outside clinic hours. The release notes say when a window is needed;
`cargo ops upgrade` says so too, before anything is applied.

---

## The full-day clinical drill

The suite `clinical-day` of `crates/browser-tests`. This is the acceptance test
for the product: book, check in, room, chart, sign, order, result, charge, claim,
remit, pay, check out, audit.

It uses the staff app in a real browser, in front of the API and a database, with
the demo practice in the middle of a clinic day. Axe runs on every screen it
visits, at 1440, 768 and 375 pixels wide - and below 1024 the navigation rail
collapses behind a Menu button and becomes a dialog, so the narrow windows
exercise a genuinely different shell.

**Every act is a scene of its own, with a practice of its own.** A scene that
fails takes no other along, and any of them can be run alone. What a scene does
is saved, and it reads back from another page what it has saved.

**The last scene is played by several people in one practice.** Then an
administrator reads in the audit trail what each of them did: that is where the
drill proves that what happened was written down, by whom, and in which order.

**In step 10 a person posts a remittance.** One comes in through `POST
/bff/v0/remittances`, and nothing posts it by itself. Whoever works through them
presses "Post the payment" and is asked once more, and then the money is in the
ledger. Lines that fit no claim are not posted. They stay in the exception
queue until somebody has decided about them.

Without a browser or a database it ends with 2 and says what is missing. It never
passes by not running.

---

## CI

Four jobs of `.github/workflows/ci.yaml`:

| Job                               | What it proves                                       | Budget                         |
| --------------------------------- | ---------------------------------------------------- | ------------------------------ |
| `Migrations`                      | what a new migration would break                     | -                              |
| `Clinical day, portal and layout` | the drill above, the portal, and the layout of pages | -                              |
| `Install drill`                   | `cargo ops setup` on a machine that has nothing yet  | 30 min, asserted               |
| `Backup and restore drill`        | backup, proof, a lost database, and getting it back  | 15 min, asserted for the proof |

The install and backup legs are by far the slowest in the pipeline. That is a
deliberate trade: the claims they check are ones a clinic otherwise discovers at
the worst possible time.

The upgrade gate rides on those two legs rather than getting one of its own: the
install leg has rows and no backup, so `cargo ops upgrade` must say that the data
is at risk, and still exit 0 because it only looks; the backup leg has a verified
backup, so the same command must have nothing to object to. Both assert the exit
code, because a gate that turns the safe command into a refusal is a regression a
passing drill cannot see.

The budgets are asserted, not just measured: `xtask within` runs the command and
fails when it took longer. If a change makes the install take thirty-one minutes,
CI says so rather than letting the documentation quietly become false. What each
step of the two legs runs is in `crates/xtask/src/drill.rs`.

Conventions, matching the rest of `.github/workflows`: every action pinned to a
full SHA with a trailing version comment, `permissions: {}` or `contents: read` at
the top and whatever a job needs besides at that job, `persist-credentials: false`
on every checkout, and no `secrets: inherit`.

---

## Downtime mode

Three states, because they need three different messages: `online`, `degraded`
(the server is up, the database is not) and `offline` (nothing answers). Three more
messages are about something that was sent from a page:

- **It is not certain whether your last change was saved**: no answer came, so nobody
  knows whether it was made.
- **Your last change was not finished**: the answer was a question, or a mistake to put
  right, and whoever sent it had gone on to another page already.
- **The answer is not shown**: it was another page, mostly the one for signing in, and
  what was typed on this one would have been lost.

**The browser asks the app and not the API.** `/api/health` is an address of the
app, which makes the check from inside the network, by service name. The API is
another origin, and a request that the browser blocks looks like a server that is
down, which would show a permanent "cannot reach openrunic" banner on a completely
healthy stack. The words are in the page from the start, because they are needed
when nothing can be fetched any more. `crates/client/README.md` describes how the
program in the browser shows them, under `data-connection`.

**Readiness, not liveness.** `/healthz` proves the API process is running, and a
process whose database has gone is running perfectly while unable to answer a
single clinical question. `/readyz` runs `SELECT 1` and answers 503 when it
fails, so the outage is visible to the web application _and_ to the container
runtime - the API's Docker healthcheck reads `/readyz` for the same reason.

Both are open to everybody. A healthcheck has no credentials
and never will; an authenticated readiness probe would answer 401 forever, the
container would never turn healthy, and nothing depending on it would start.

The health route distinguishes the two failures by status code, and the
distinction carries the whole message: **503** means the API answered and cannot
serve (database outage, "records cannot be saved"), **502** means the API did not
answer at all (total outage, "cannot reach openrunic"). Collapsing both into 503
makes the banner say "read-only" during a total outage, which is wrong.

To be tried against the compose stack in all four states whenever this changes: healthy (no banner),
`docker compose stop postgres` (degraded), `docker compose stop api` (offline),
and recovery (banner clears by itself).

---

## What the ops CLI is allowed to read

`openrunic-ops` reads and writes files the operator names. That is the job:
`restore` exists to be pointed at an archive carried in from a different machine.
So "this path came from an argument" is the design, and the useful question is
not whether a path is a variable but where the value came from. There are four
sources, and they are the whole list:

1. **The installation itself.** `docker-compose.yml` and
   `crates/database/migrations`, in the folder the command was built in or, when
   that is none, in the one around the folder it is called from.
2. **`.env` beside the compose file.** `OPENRUNIC_BACKUP_DIR` is resolved against
   the repository root, so an absolute value wins. That is deliberate - backups
   belong on a different disk - and the file is the operator's own, held at mode
   0600 by `cargo ops setup` on every run.
3. **Arguments the operator typed**: the manifest path for `verify-backup` and
   `restore`, `--dir` for `lint-migrations`.
4. **A field inside a backup manifest**: `archive`.

Only the fourth crosses a trust boundary. A manifest is a file from somewhere
else by the time it is read - another disk, removable media, a rebuilt server -
and the restore turns that field into a path. `crates/ops/src/manifest.rs` holds it
to a plain filename beside the manifest: not absolute, no separator of either
platform's kind, not `.` or `..`. `crates/ops/tests/ops/manifest.rs` has the
cases, among them a climb out of the folder with either kind of separator.

The first three are the operator, on their own machine, in a shell they already
have. Constraining those would not remove an ability they lack; it would only
break restoring a backup that lives somewhere else.

Two related properties, since they are what make the above sufficient: nothing in
this crate runs through a shell, and the two values that reach SQL text rather
than a bind parameter - a database name and a sample patient id - have to be a
plain name and a UUID.

**This reasoning expires** if `cargo ops` ever gains an entry point that is not a
local operator - an HTTP trigger, a daemon, a job that takes its arguments from a
queue - or if a fifth path source appears. Either of those changes who supplies
the value, which is the only thing this rests on.

---

## Known gaps

Written down because a gap nobody has named is a gap nobody will close.

**Authentication has to be configured, and it is silent about being absent in
exactly one direction.** With the OIDC settings in place, the API verifies every
bearer token against the provider's published key set and the web app redirects
staff there to sign in. Without them, the stack runs with
`OPENRUNIC_AUTH_MODE=demo-tokens`, which maps published tokens onto the people of
the demo practice, and the API says on every boot that nobody is kept out. The
API by itself, outside the Compose file, does not start in production without
either.

Half of the OIDC settings do not fall back: the API refuses to start with two of
the three present, saying they must be set together or not at all. So the failure
mode to watch for is not a typo in a value, which fails at the first token, but a
deployment that never set them and nobody noticed. The boot message is what says
so.

**The patient portal has no image yet.** `crates/portal` is a program like the
other two, and the Compose file does not start it.

**A backup does not have the files behind documents.** See above. Whoever restores
one without them has charts whose attachments cannot be opened.

**The install budget is measured on one machine shape.** Almost all of it is
compilation. A release publishes the images of the API and of the staff app, but not
the one that gets the database ready, and the Compose file builds all three. With
published ones the first run would take about a minute, and that is the obvious
next improvement to the operator experience.
