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
practice.record([&entry]).await?;
practice.commit().await?;
```

| Question                                          | Entry point                                                                |
| ------------------------------------------------- | -------------------------------------------------------------------------- |
| Which rows are there?                             | `Practice::list`, `find`, `count`, with a `Filter` and an `Order`          |
| What does each of very many rows say?             | `Practice::each`, which reads them one after the other and keeps none      |
| Add a row, or change some                         | `Practice::insert`, `update`; the answer is the row as the database has it |
| Change a row that nobody else changes meanwhile   | `Practice::hold`, and then `update`                                        |
| Is it there already?                              | `Error::taken`, which names the constraint                                 |
| Does it name a row that is not there?             | `Error::dangling`, which names the columns                                 |
| Does it name one in the chart of another patient? | `Practice::insert_in_chart`, `update_in_chart`, and then the same          |
| Is there a value in it that cannot be kept?       | `Error::unfit`                                                             |
| Write down who did what, and check that later     | `Practice::record`, `audit::verify`                                        |
| Get a database ready for an installation          | the command `openrunic-database migrate`                                   |
| Use a database that was made from a backup        | the command `openrunic-database grant`                                     |
| Bring the tables up to date, and nothing else     | `Database::migrate`                                                        |
| Is there a practice yet?                          | `Database::practices`, for the owner of the tables                         |
| Something to look at without any real patient     | `Database::seed`                                                           |
| A database for a test, and a practice to go in it | `testing`, with the feature of that name                                   |

## Rows

A row is written from anything whose fields are named like the columns, and read into the struct of
its table. Both go through JSON, and Postgres converts: an identifier, a moment, an amount or one of
the values of an enum is checked by the database that has to keep it. What an insert leaves out gets
the value the table has for it.

- **Nothing is kept until `commit`.** A practice that is let go of undoes everything, whether that
  was an error or somebody who closed the page.
- **Nobody waits for good.** The database gives up on a row that somebody else is changing after four
  seconds, on a statement after five, and on an open practice that asks nothing after thirty. A connection
  that says nothing for ten seconds is closed; for the answer to `commit` it gets a minute, and so does each
  step of adding the demo practice, which nobody at a desk is waiting for. `Error::busy` tells the first of
  these from the others.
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

| Option                        | What it does                                                                     |
| ----------------------------- | -------------------------------------------------------------------------------- |
| `sslmode=verify-full`         | Encrypts, and connects only to a server that can prove it is that host           |
| `sslrootcert=/path/ca.pem`    | The same, believing this authority instead of the ones the machine knows         |
| `sslmode=disable`, or neither | Does not encrypt. For a database on the same machine or the same private network |
| `connect_timeout`             | How many seconds connecting may take. Without it, five                           |
| `application_name`, `options` | As Postgres documents them                                                       |
| `schema=public`               | Nothing. Older installations have it, and the tables are always there            |

`prefer`, `require` and `verify-ca` mean `verify-full` here. Any other option is refused when the
process starts, because one that is silently ignored is worse than one that is not there.

## Setting up a database

`openrunic-database migrate` gets a database ready, and nothing else may use the database before it
has succeeded. It waits until the database answers, applies the migrations that are new, gives the
role of the application its rights, and adds [the demo practice](#the-demo-practice) when there is
no practice at all. It reads these variables, and one that is blank counts as one that is not there:

| Variable                     | What it says                                                                 |
| ---------------------------- | ---------------------------------------------------------------------------- |
| `DATABASE_URL`               | The address, as the owner of the tables. The only one that has to be there   |
| `DIRECT_URL`                 | Another address to use instead, when the first one leads through a pooler    |
| `OPENRUNIC_DB_APP_USER`      | The role that the application connects as. Without it, `openrunic_app`       |
| `OPENRUNIC_DB_WAIT_ATTEMPTS` | How often to try to reach the database, a second apart. Without it, 60 times |
| `OPENRUNIC_SEED`             | `never` for no demo practice. Without it, `if-empty`. No other word adds one |
| `OPENRUNIC_ENV`              | With `production` it stops at an empty database, unless the seed is `never`  |

It ends with 0, or with 1 and the reason in the last line. It can be run as often as you like, and
it has to be run after an update. In a checkout of the repository,
`cargo run -p openrunic-database -- migrate` runs it. It reads no `.env`: that is what Docker Compose
does with it.

A role that has rights already keeps those it has, so whoever runs openrunic can be stricter than this
is. What it must never have, such as to change the audit trail, is taken away every time.

`openrunic-database grant` gives the role of the application its rights and applies nothing. That is for
a database that was made from a backup without them, also when an earlier release is to go on with it.
When there is no such role, it says how to make one, as `migrate` does, and ends with 1.
`cargo ops restore` does it by itself.

openrunic needs a database of its own. One that has the tables of another program in it is refused
and left as it is.

An earlier release could leave a migration half done. Then this stops, names it, and applies nothing.
Look for what that migration has left behind, take it back, and say that you have:

```sql
UPDATE "_prisma_migrations" SET "rolled_back_at" = now()
 WHERE "migration_name" = '<name>' AND "finished_at" IS NULL;
```

The record has the SHA-256 of every migration that was applied. When it is another one than that of the
file in this release, somebody applied something else under the same name, and this stops as well, names
the migration and applies nothing. Compare the tables with what the file makes, put right what differs,
and write down that it is the same again. `sha256sum migrations/<name>/migration.sql` says what to write:

```sql
UPDATE "_prisma_migrations" SET "checksum" = '<SHA-256 of the file>'
 WHERE "migration_name" = '<name>' AND "rolled_back_at" IS NULL;
```

A name that this release does not know is from a later one, and is left as it is.

The application must not connect as the owner of the tables. Somebody who administers the server
makes a role for it, once, in `psql`. The second line asks for its password, which then is neither in
a history nor in the log of the server:

```sql
CREATE ROLE openrunic_app LOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE;
\password openrunic_app
```

What `migrate` gives that role is to read, add, change and delete rows, and for the audit log and the
other ledgers only to read and add. When the role is not there yet, it says so and does the rest.
Make the role then, and run it once more. A role that the policies would not hold is refused: one
with `SUPERUSER` or `BYPASSRLS`, one that owns tables, or one that belongs to a role like that. So is
one that could empty a table or rewrite a ledger all the same, because everybody may or a role it
belongs to. Take the role out of the other one, or take that right away, and run this once more. Where
a host puts the roles that are made in its console into such a group, make one with the command above.

A database is refused as well while the policy of one of its tables is switched off. The message has the
command that switches it on again.

The address can name the role as well, and then the variable does not count:

```text
postgresql://owner:password@host/openrunic?options=-c%20openrunic.app_role%3Dmy_role
```

You can take more rights away from the role than this does, and they stay away. To see for yourself
what it has:

```sql
SELECT count(*) FILTER (WHERE relrowsecurity AND relforcerowsecurity) = count(*) AS all_protected,
       has_table_privilege('openrunic_app', '"Patient"', 'SELECT') AS can_read,
       has_table_privilege('openrunic_app', '"AuditEvent"', 'UPDATE, DELETE') AS can_rewrite,
       bool_or(has_table_privilege('openrunic_app', oid, 'TRUNCATE')) AS can_empty
  FROM pg_class
 WHERE relnamespace = 'public'::regnamespace AND relkind = 'r' AND relname <> '_prisma_migrations';
```

The first two have to be true, and the others have to be false.

A migration that was applied is never edited, so a few of them still send the reader to
`packages/database/README.md`. That is this file.

## Changing the tables

1. Write the SQL in a new folder under `migrations/`, named after the date
   and what it does.
2. Add its name to the end of `MIGRATIONS` in `src/migrate.rs`.
3. Change the structs in `src/tables/`. A test compares every struct and every enum with the table
   the migrations made, column by column.

**Never edit a migration that has been merged**, not even a comment. The databases that have it will
not run it again.

A new table needs `ENABLE` and `FORCE ROW LEVEL SECURITY` and the same policy as the others:

```sql
CREATE POLICY "tenant_isolation" ON "Letter"
  USING ("tenantId" = nullif(current_setting('openrunic.tenant_id', true), '')::uuid)
  WITH CHECK ("tenantId" = nullif(current_setting('openrunic.tenant_id', true), '')::uuid);
```

Without a practice there is no row, so a statement that forgot to say whose rows it wants finds
nothing instead of somebody else's. `nullif` is needed: a setting that was made for one transaction
reads as an empty text after it, and an empty text is no `uuid`. The practice is set for a transaction
and never for a session, because the next one on the same connection belongs to somebody else. The
tests fail for a table without the policy. One that is only ever added to also belongs in `LEDGERS`, in the same
file as the names of the migrations.

**A migration that changes rows says whose.** The owner is held to the policies too, unless it is a
superuser. So on a managed Postgres a plain `UPDATE` finds no row, reports success and leaves everything
as it was, and in the containers of this repository it works. To go through all practices, take the policy
off the list of them, read it, and undo that at once. Leave all the others in force:

```sql
DO $$
DECLARE
  practices UUID[];
  practice UUID;
BEGIN
  BEGIN
    ALTER TABLE "Organisation" NO FORCE ROW LEVEL SECURITY;
    SELECT array_agg("id") INTO practices FROM "Organisation";
    RAISE EXCEPTION USING ERRCODE = 'OR001';
  EXCEPTION WHEN SQLSTATE 'OR001' THEN
    NULL;
  END;
  FOREACH practice IN ARRAY coalesce(practices, '{}') LOOP
    PERFORM set_config('openrunic.tenant_id', practice::TEXT, true);
    UPDATE "Patient" SET ... WHERE "tenantId" = practice;
  END LOOP;
  PERFORM set_config('openrunic.tenant_id', '', true);
END
$$;
```

What an `ALTER TABLE` locks stays locked until the migration is over, and every row that somebody adds
looks at the list of practices. When the block is undone, the lock goes and the variable keeps the list.

Four of the older migrations did not do this, and `20261227120000_fill_in_old_rows` makes up for it. It also moves
the orders whose report has come, because that happened to none before 0.6.0, and puts one form of the demo practice
right. The tests fail for a new one that changes rows without setting the practice.

Each migration runs in one transaction with the line that records it, so one that fails leaves
nothing behind. The record is a table called `_prisma_migrations`, as earlier releases left it.

## The audit log

An entry carries the hash of the one before it, so an entry that was changed, removed or put in
later shows. `record` adds entries in the same transaction as what they are about: either everything
is kept or nothing. Whoever adds some waits for the others in the practice who are doing so, so hand
over all of them at once, right before `commit`. `audit::verify` follows the log and says where it breaks, or answers with the last entry it
checked. Keep that answer, and the next check goes on from there.

What is hashed is fixed for good, down to the order of the names and the way a number is printed.
Every entry ever written is checked by it.

## The demo practice

`openrunic-database seed` adds a practice with five facilities and twenty patients in the middle of a
clinic day, laid out around the day it runs on, and lists how many rows of what that was: people wait,
sit in rooms and are with a clinician, results wait for somebody to look at them, and claims are drafts,
sent, paid or denied. It takes the address from the same variables as `migrate`. Apart from the dates the
practice is the same every time. Everybody in it is invented and has to look it: `src/demo.rs` says what to keep to
when changing `seed/demo.jsonl` or `seed/day.jsonl`, and `src/day.rs` how to read the second one.

`Database::demonstrate(today)` does that for whichever day is asked for, and `testing::demonstration` gives
a test a copy of it. `Database::seed` and `testing::demo` have the practice without that day. It is closed
then, with a week of work behind it, which is all that most tests need.

Nothing is ever deleted here, so invented patients that end up next to real ones stay there. That is
why `seed` refuses with an `OPENRUNIC_ENV` other than `development`, with an `OPENRUNIC_SEED` other
than `if-empty`, and when the database has a practice or it cannot be told whether it has one. It also
refuses with `NODE_ENV=production`. That was how a server said it before 0.6.0, and one that was set
up then may say nothing else. Nothing but this reads it any more. In a demo environment,
`OPENRUNIC_SEED_FORCE=1` adds the practice all the same.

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
later runs use it again. One that finds it larger than a gigabyte makes it anew, so do not start
another run next to a long one. Another crate that needs one turns on the feature `testing` for its tests
and asks `testing::database()` for it and `testing::practice()` for a practice of its own.
