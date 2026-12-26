# `openrunic-ops`

What somebody who hosts openrunic runs. It is typed twice a year and at the worst possible moment, so
every command says what it does and what came of it and, wherever there is something to do next, what
that is.

| What for                                                             | `openrunic-ops ...`                                                                            |
| -------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Has this machine what openrunic needs?                               | `doctor`                                                                                       |
| Install it, or start it again                                        | `setup [--skip-build]`                                                                         |
| Take a backup                                                        | `backup`                                                                                       |
| Can that backup be restored?                                         | `verify-backup [manifest]`                                                                     |
| Bring a backup back                                                  | `restore [manifest] [--into <database>] [--yes]`                                               |
| What would an upgrade do? With `--apply`, do it                      | `upgrade [--apply] [--force]`                                                                  |
| Does a migration destroy data, or break the version that is running? | `lint-migrations [--annotate] [--strict] [--dir <path>]`                                       |
| May this code system be loaded?                                      | `terminology verify --manifest <path> --content <path> [--format ndjson\|tsv] [--emit <path>]` |

It ends with 0 when it did what it is for and with 1 when not. What it did and what it found is on
standard output, and the reason why it had to stop on standard error.

## What it works on

The installation it was built in or, when that is none, the one around the folder it is called from.
That is the folder with openrunic's own `docker-compose.yml`. The one of another application can have a
service called `postgres` too, so it does not count.

Every statement and every dump goes through `docker compose exec` into the container of the database.
Its port is not open on the machine, and must not have to be. That is why `openrunic-database`, which
connects to an address, is only used by the tests here.

`.env` is read as Docker Compose reads it, because the same file sets up the containers. Only a `$` and
a `\` mean nothing special here, so these settings cannot be made of others.

| Setting                        | Without it  | What it is                                                                  |
| ------------------------------ | ----------- | --------------------------------------------------------------------------- |
| `POSTGRES_USER`, `POSTGRES_DB` | `openrunic` | The owner of the database, and its name                                     |
| `OPENRUNIC_BACKUP_DIR`         | `./backups` | Where backups are kept, seen from the installation                          |
| `OPENRUNIC_BACKUP_RETAIN_DAYS` | `30`        | For how long. With `0`, or anything that is no number, none is ever deleted |
| `WEB_PORT`, `API_PORT`         | 3000, 4000  | What `setup` tells the operator to open                                     |

## Secrets

`setup` makes one for every line of `.env` that says `generate-me`.

- **It goes into that file and nowhere else.** What is printed are the names, so that somebody can
  show what they see to anybody they ask for help. The file belongs to its owner alone before the
  first secret is in it.
- **One that is there is never replaced.** The database knows its password from the first start, and
  would not learn of another. Everything else in the file stays as well, byte for byte.
- **What another program says about an error goes through `redact`.** `psql` can put the whole address
  of the database into it. What containers say while they start is passed on as it is.
- **No program is started through a shell**, and the name of a database has to be a plain name.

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
- **Nothing is dropped before the archive has been looked at**: whether it is the one the manifest
  describes, and whether Postgres can read it.
- **After a restore over the live database, the preparing step of the stack runs.** A restored
  database gives no rights to the role the API connects as. When the release has migrations that the
  backup does not have, the step does not run, because it would apply them. Somebody may be going back
  because of one of them, so what comes next is for them to say.
- **Old backups are deleted only after a new one has worked**, and only files with the names this
  gives them.

## Upgrades

Without `--apply` nothing is changed, whatever else is typed. With it, the tables come first and the
containers after them, so the version that is running never misses anything. It stops before the
first step when a migration is destructive, or when there is data and no backup. `--force` goes on
all the same, and says so.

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
