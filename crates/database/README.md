# `openrunic-database`

Every table, and the one way to reach a practice's rows.

Postgres is where the record is kept. This crate has a struct for each table, the migrations that
made them, and a transaction that belongs to one practice. FHIR is something the API speaks at its
edge, and nothing here knows about it.

```rust
let database = Database::at(address)?;
let practice = database.practice(id).await?;

let booked = Filter::default().is("patientId", patient).is("status", AppointmentStatus::Booked);
let next: Vec<Appointment> = practice.list(&booked, &[Order::Rising("start")], 0..5).await?;

let note: ClinicalNote = practice.insert(&new_note).await?;
practice.record(&entry).await?;
practice.commit().await?;
```

| Question                                          | Entry point                                                                |
| ------------------------------------------------- | -------------------------------------------------------------------------- |
| Which rows are there?                             | `Practice::list`, `find`, `count`, with a `Filter` and an `Order`          |
| Add a row, or change some                         | `Practice::insert`, `update`; the answer is the row as the database has it |
| Is it there already?                              | `Error::taken`, which names the constraint                                 |
| Write down who did what, and check that later     | `Practice::record`, `audit::verify`                                        |
| Bring the tables up to date                       | `Database::migrate`                                                        |
| Something to look at without any real patient     | `Database::seed`                                                           |
| A database for a test, and a practice to go in it | `testing`, with the feature of that name                                   |

## Rows

A row is written from anything whose fields are named like the columns, and read into the struct of
its table. Both go through JSON, and Postgres converts: an identifier, a moment, an amount or one of
the values of an enum is checked by the database that has to keep it. What an insert leaves out gets
the value the table has for it.

- **Nothing is kept until `commit`.** A practice that is let go of undoes everything, whether that
  was an error or somebody who closed the page.
- **A moment is an `Instant`.** The columns have no zone, and Postgres drops the one that comes with
  a text instead of converting it.
- **A message never repeats a value.** What the database says about data it cannot use quotes that
  data, so for those there is only the code.
- **Nothing is deleted.** A mistake is corrected by a change of status and an entry in the audit
  log, so there is no way to delete a row here.

Identifiers are version 7 UUIDs, made here and not by the database. They are in the order they were
made in, so sorting by `id` is roughly sorting by age.

## One practice cannot see another

Two things keep them apart, and either is enough. Every statement names the practice. And every
table has a policy that shows a connection only the rows of the practice it declared, or nothing at
all when it declared none. The setting ends with the transaction, so a connection that is used again
does not remember whom it was used for.

The policies bind the owner of the tables as well. That matters to whoever writes a migration, as
described below.

## Addresses

`postgresql://user:password@host:5432/openrunic`, and after a `?`:

| Option                                           | What it does                                                                     |
| ------------------------------------------------ | -------------------------------------------------------------------------------- |
| `sslmode=verify-full`                            | Encrypts, and connects only to a server that can prove it is that host           |
| `sslrootcert=/path/ca.pem`                       | The same, believing this authority instead of the ones the machine knows         |
| `sslmode=disable`, or neither                    | Does not encrypt. For a database on the same machine or the same private network |
| `connect_timeout`, `application_name`, `options` | As Postgres documents them                                                       |

`prefer`, `require` and `verify-ca` mean `verify-full` here. Any other option is refused when the
process starts, because one that is silently ignored is worse than one that is not there.

## Setting up a database

The application must not connect as the owner of the tables. Somebody who administers the server
makes a role for it, once:

```sql
CREATE ROLE openrunic_app LOGIN PASSWORD '...' NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE;
```

Then the owner runs `Database::migrate`, which applies what is new and gives that role what it needs:
to read, add, change and delete rows, and for the audit log and the other ledgers only to read and
add. A role with another name is passed along with the address of the owner:

```text
postgresql://owner:password@host/openrunic?options=-c%20openrunic.app_role%3Dmy_role
```

It can be run as often as you like, and says whether it found the role. When the role is made later,
run it once more. A role that the policies would not hold is refused: one with `SUPERUSER` or
`BYPASSRLS`, or one that owns tables.

You can take more rights away from the role than this does, and they stay away. To see for yourself
what it has:

```sql
SELECT count(*) FILTER (WHERE relrowsecurity AND relforcerowsecurity) = count(*) AS all_protected,
       has_table_privilege('openrunic_app', '"Patient"', 'SELECT') AS can_read,
       has_table_privilege('openrunic_app', '"AuditEvent"', 'UPDATE, DELETE') AS can_rewrite
  FROM pg_class
 WHERE relnamespace = 'public'::regnamespace AND relkind = 'r' AND relname <> '_prisma_migrations';
```

The first two have to be true, and the last has to be false.

## Changing the tables

1. Write the SQL in a new folder under `packages/database/prisma/migrations/`, named after the date
   and what it does.
2. Add its name to the end of `MIGRATIONS` in `src/migrate.rs`.
3. Change the structs in `src/tables/`. A test compares every struct and every enum with the table
   the migrations made, column by column.

**Never edit a migration that has been merged**, not even a comment. The databases that have it will
not run it again.

A new table needs `ENABLE` and `FORCE ROW LEVEL SECURITY` and the same policy as the others. The
tests fail for a table without. One that is only ever added to also belongs in `LEDGERS`, in the same
file as the names of the migrations.

A statement that changes rows sees none of them, because the owner is held to the policies too. So a
migration says which practice it is changing, or takes the policy off that table and puts it back:

```sql
SELECT set_config('openrunic.tenant_id', '<practice>', true);
UPDATE "Patient" SET ...;

-- For every practice at once:
ALTER TABLE "Patient" NO FORCE ROW LEVEL SECURITY;
UPDATE "Patient" SET ...;
ALTER TABLE "Patient" FORCE ROW LEVEL SECURITY;
```

Each migration runs in one transaction with the line that records it, so one that fails leaves
nothing behind. The record is a table called `_prisma_migrations`, as earlier releases left it.

## The audit log

An entry carries the hash of the one before it, so an entry that was changed, removed or put in
later shows. `record` adds one in the same transaction as what it is about: either both are kept or
neither. `audit::verify` follows the log and says where it breaks.

What is hashed is fixed for good, down to the order of the names and the way a number is printed.
Every entry ever written is checked by it.

## The demo practice

`Database::seed` adds a practice with two facilities, twenty patients and a week of work. It is the
same every time. Everybody in it is invented and has to look it: `src/demo.rs` says what to keep to
when changing `seed/demo.jsonl`.

## Tests

They need a Postgres of their own, and `DATABASE_URL` has to be the address of its administrator:

```sh
export PGPASSWORD="$(openssl rand -hex 16)"
docker run --rm --detach --name openrunic-tests --publish 127.0.0.1:5432:5432 \
  --env POSTGRES_PASSWORD="$PGPASSWORD" postgres:17-alpine
export DATABASE_URL="postgresql://postgres:$PGPASSWORD@127.0.0.1:5432/postgres"
cargo test -p openrunic-database
```

Without it they fail and say so. The first run makes a database with every migration in it, and
later runs use it again. Another crate that needs one turns on the feature `testing` for its tests
and asks `testing::database()` for it and `testing::practice()` for a practice of its own.
