# `openrunic-ops`

What somebody who hosts openrunic runs. It is typed twice a year and at the worst possible moment, so
every command says what it does and what came of it and, wherever there is something to do next, what
that is.

| What for                                                             | `cargo ops ...`                                                                                |
| -------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Has this machine what openrunic needs?                               | `doctor`                                                                                       |
| Install it, or start it again                                        | `setup [--skip-build]`                                                                         |
| Take a backup                                                        | `backup`                                                                                       |
| Can that backup be restored?                                         | `verify-backup [manifest]`                                                                     |
| Bring a backup back                                                  | `restore [manifest] [--into <database>] [--yes]`                                               |
| What would an upgrade do? With `--apply`, do it                      | `upgrade [--apply] [--force]`                                                                  |
| Does a migration destroy data, or break the version that is running? | `lint-migrations [--annotate] [--strict] [--dir <path>]`                                       |
| May this code system be loaded?                                      | `terminology verify --manifest <path> --content <path> [--format ndjson\|tsv] [--emit <path>]` |

The first call on a machine builds them, which takes Rust and a C compiler. Rust uses the C compiler only to link,
because no package in here brings any C along. [docs/self-hosting.md](../../docs/self-hosting.md#what-you-need) says how to
install both.

It ends with 0 when it did what it is for and with 1 when not. What it did and what it found is on
standard output, and the reason why it had to stop on standard error.

Only `restore` over the live database knows more answers. For whoever starts something next it is not enough
that all of the backup is back:

| It ends with | What the backup and this release have                                | Who can go on with the data                                     |
| ------------ | -------------------------------------------------------------------- | --------------------------------------------------------------- |
| 0            | The same migrations                                                  | This release                                                    |
| 3            | The backup lacks some of this release, so an earlier one has left it | That one, and this one after an upgrade                         |
| 4            | The backup has some that this release does not know                  | A later one, and this one only when that has taken nothing away |

After a 3, `docker compose up` would apply what is missing without any of the checks of `upgrade`, and
`docker compose restart` would start this release on tables that it does not know. After a 4, nothing here can
say whether this release still finds what it reads. When the backup lacks some as well, neither release follows the
other, and only the one that it is from can go on with it.

**What a restore says at its end is one way to go on, and never two that do not go together.** Only a database that
this release knows is to be started with it, and only one that merely lacks something is to be upgraded. A restore
that has lost something, or could not give the rights, says what to do about that and names no way to go on yet.

## What it works on

The installation it was built in or, when that is none, the one around the folder it is called from.
That is the folder with openrunic's own `docker-compose.yml`. The one of another application can have a
service called `postgres` too, so it does not count.

Every statement and every dump goes through `docker compose exec` into the container of the database.
Its port is not open on the machine, and must not have to be. That is why `openrunic-database`, which
connects to an address, is only used by the tests here.

`.env` is read as Docker Compose reads it, because the same file sets up the containers. Only a `$` and
a `\` mean nothing special here, so these settings cannot be made of others.

| Setting                        | Without it  | What it is                                                                                |
| ------------------------------ | ----------- | ----------------------------------------------------------------------------------------- |
| `POSTGRES_USER`, `POSTGRES_DB` | `openrunic` | The owner of the database, and its name                                                   |
| `OPENRUNIC_BACKUP_DIR`         | `./backups` | Where backups are kept, seen from the installation                                        |
| `OPENRUNIC_BACKUP_RETAIN_DAYS` | `30`        | For how long. With `0`, or anything that is no number, none is ever deleted               |
| `WEB_PORT`, `API_PORT`         | 3000, 4000  | What `setup` tells the operator to open                                                   |
| `OIDC_ISSUER`                  | none        | Where `setup` says that staff sign in, in place of the tokens for the demo                |
| `OPENRUNIC_SEED`               | `if-empty`  | With `never` and no `OIDC_ISSUER`, `setup` says how to begin with a practice of one's own |

## Secrets

`setup` makes one for every line of `.env` that says `generate-me`. When a release needs a setting that
the file does not have, it adds that line. Which those are is what `docker-compose.yml` has no default
for.

- **It goes into that file and nowhere else.** What is printed are the names, so that somebody can
  show what they see to anybody they ask for help. The file belongs to its owner alone before the
  first secret is in it.
- **One that is there is never replaced.** Everything else in the file stays as well, byte for byte.
- **What a database was made with is not changed behind its back.** It knows its passwords from the
  first start, and would not learn of others. So when there is a database, a password in `.env` that is
  still `generate-me`, or the word that the releases before 0.6.0 took by themselves, is only named. One
  that is missing or blank is asked for, and until somebody has put it back nothing is written and nothing
  is started. So is the name that the API has in the database. It is the same when there is no `.env` at
  all: new passwords would lock everybody out.
- **What another program says about an error goes through `redact`.** `psql` can put the whole address
  of the database into it. What containers say while they start is passed on as it is.
- **No program is started through a shell**, and the name of a database has to be a plain name.

## Starting again

`setup` can be run on an installation in use. Then it starts the database first and looks at it. When the
release has migrations that a database with rows does not have, it starts nothing else and points to
`upgrade`, because that looks for a way back first and this does not. When the database has migrations
that the release does not know, it starts nothing else either, whether or not there are rows: nobody here
knows what a later release has changed. That is so after somebody has checked out an earlier release, and
after a restore of a backup from a later one. A first run that broke off has no rows yet, and is finished.

## Backups

A backup is an archive of `pg_dump` and, beside it, a manifest: the hash of the archive, the
migrations, the number of rows in each table, and a digest of all there is about one patient.

- **Both files are from one moment.** A transaction holds on to it, and `pg_dump` is given the same
  one. Nobody stops working for a backup, and a good one must not be called a bad one for a row that
  came in between.
- **A backup that fails leaves nothing behind**, and none is ever written over another. An archive
  without a manifest is what is left of one that was interrupted.
- **The manifest has version 1.** Every release has to read the backups of the ones before it, so
  another shape needs another number.
- **A manifest is a file from somewhere else.** It may only name an archive beside itself, and has to
  have something to compare. Otherwise a check without anything to check would say that all is well.
- **`verify-backup` restores into a database called `openrunic_verify`.** That stays until the next
  time, for whoever wants to look at what is different. It is as confidential as the live one.
- **That it was good is written down**, in a file beside the two that ends in `.verified`. `upgrade` asks
  for it, and it is taken away again when a later look finds something wrong or breaks off at the backup.
  A file that cannot be read at that moment, or a server that does not answer, says nothing about the
  backup, so then it stays.
- **That it was good is not that it is.** A disk that was full, or a copy that broke off, can have left
  only a part of a backup since. So `upgrade` reads the manifest and compares the archive with it again.
- **A restore first makes a database of its own.** Whether an archive can be read to its end is only
  known when it has been. Then the two change their names in one transaction, so there is always one
  live database and never half of one. The one that was replaced stays, because somebody may need what
  was written into it after the backup. It takes up room until they drop it.
- **Every restore gives the role the API connects as its rights in the database it has made.** An
  archive says nothing about any role. What gives them is what every migration ends with, in the same
  container, so there is one place that knows which they are. Nothing is applied. When the release has
  migrations that the backup does not have, somebody may be going back because of one of them, so what
  comes next is for them to say.
- **Old backups are deleted only after a new one has worked**, and only files with the names this
  gives them. The newest that was verified and is still whole stays, however old it is, or the newest
  before the new one when there is none like that. Nobody knows yet whether the new one is any good.
  A verified one that cannot be read at that moment may be whole all the same, because a disk can fail
  to answer once. So it stays as well, and `backup` names the file.
- **A word that a command does not know what to do with ends it before anything is done.** `restore --into=copy --yes`
  would otherwise replace the live database, because the name stands after a blank here. So would `restore copy --yes`
  behind the name of a backup, where somebody has forgotten the flag.
- **A folder for backups outside the installation is not made.** It can be on a disk that is not mounted, and the backup
  would be on the disk of the database without anybody knowing. So a missing one ends the command.
- **Which backup is the newest goes by the names.** When that one is from after now, the clock is wrong or was, and
  nobody can say which one is meant. So `verify-backup` and `restore` want its name then, and an upgrade does not count
  on it, nor on an older one as long as it is there. Once the clock is right, it belongs in another folder. `backup` passes
  it over when it deletes old ones.
- **An image that may not do gets a tag of its own.** It is `restore` for the one that gives the API its rights, and
  `upgrade` for the one that applies the migrations of an upgrade. The one that the stack starts with applies every
  migration in it. What is checked out can be a release that nobody has installed yet, or one whose migrations fail, and
  the version that runs has to be able to start again.

## Upgrades

Without `--apply` nothing is changed, whatever else is typed. With it, the tables come first and the
containers after them, so the version that is running never misses anything. It stops before the
first step when

- a migration is destructive,
- a later release has changed the database,
- there is data, and the newest backup is not whole, not verified or more than a day old, or
- the containers of the release would not start because a setting waits for its value.

`--force` goes on all the same, and says so. **Only a destructive migration without such a backup is
never applied.** It needs `--force` in any case, so that word cannot also mean that nobody wants a way
back.

When the migrations fail, it says whether the version before can go on. It can as long as nothing was taken
away, and the database is asked for that: the step can end before its first migration, for example when the
image cannot be built.

It does not take that backup itself. One that is taken by what is about to change the database is
one that nobody has verified.

## The linter

It goes through the history of migrations from the first to the last and remembers every table and
column, because a statement alone does not say what a column was before.

| Rule                       | What it finds                                                                           |
| -------------------------- | --------------------------------------------------------------------------------------- |
| `drop-table`               | A table is dropped                                                                      |
| `drop-column`              | A column is dropped                                                                     |
| `not-null-without-default` | A column must have a value, and rows that are there have none                           |
| `type-narrowing`           | A type becomes one that is not known to hold everything the old one held                |
| `rename`                   | A table, a column, a constraint or a type gets a name the running version does not know |

A table that the same migration creates has no rows and no users yet, so what happens to it is only
reported when it changes a type or a name.

**A type it does not know is reported.** A false alarm costs a reviewer half a minute, and a miss
costs a restore. **A statement it does not know is not.** `TRUNCATE`, `DELETE`, `DROP TYPE`, `DROP
SCHEMA`, a renamed view or sequence, and what is inside a function or a `DO` block are for a person
to read.

It never says no unless it is asked to with `--strict`. Taking something away is the second half of a
change that was announced a release ago. What must not happen is that nobody notices it.

## Tests

They run the command against a real Postgres, with a `docker` in its way that only does what the test
expects. What that passes on to the database runs in its container, so `DATABASE_URL` has to be the
address of a Postgres in a container on this machine. The
[README of `openrunic-database`](../database/README.md#tests) has the commands that start one.

```sh
cargo test -p openrunic-ops
```
