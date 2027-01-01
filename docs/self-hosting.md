# Running openrunic in your practice

This guide is for the person who looks after the computers at a clinic. It does
not assume you have written software. It does assume you can open a terminal on
a Linux server, copy and paste a command, and read what comes back.

If you get stuck, the [Troubleshooting](#troubleshooting) section at the end is
organised by what you see on screen, not by what is wrong underneath.

> **Read this before you put real patient records into openrunic.**
>
> openrunic signs people in against your own identity provider, and it is off
> until you configure it. Set `OIDC_ISSUER`, `OIDC_AUDIENCE` and `OIDC_JWKS_URI`
> and the API verifies every token against your provider's published keys.
>
> A deployment that sets none of them falls back to a short list of demo tokens
> that are published in the source code, and then anyone who can reach the server
> can read everything in it. The software prints a banner saying so every time it
> starts. The [Security](#security) section has the full list.
>
> Today openrunic is safe to evaluate on a machine you control, on a network
> nobody else is on. It is not yet safe to hold a real patient record. The
> [Security](#security) section says what has to change before that is true.

---

## What you need

|                  | Minimum                                                               | Comfortable                                 |
| ---------------- | --------------------------------------------------------------------- | ------------------------------------------- |
| Operating system | Any Linux with Docker. Debian 12 and Ubuntu 24.04 are what we test on | same                                        |
| CPU              | 2 cores                                                               | 4 cores                                     |
| Memory           | 4 GB                                                                  | 8 GB                                        |
| Disk             | 20 GB free                                                            | 50 GB free, plus somewhere else for backups |
| Software         | Docker Engine 24 or newer, with the Compose plugin                    | same                                        |

You do **not** need to install a database or a web server. Both run inside
containers that openrunic builds for you.

`cargo ops setup` stops below 10 GB of free disk. Count on 20 all the same, because
records and backups grow.

Rust is a separate question. The commands for setup, backups and upgrades run
from this repository rather than from inside a container, and the first of them
takes a minute or two longer, because it builds them. So a machine that will be
looked after wants two more things:

- [rustup](https://rustup.rs), which installs Rust,
- a C compiler, which Rust calls to put a program together. On Debian and Ubuntu
  `sudo apt install build-essential` installs it, and on a Mac
  `xcode-select --install`. Without it the first command stops and says that the
  linker `cc` was not found.

Step 3 below is the path for a machine that has neither.

Check what you have:

```bash
docker version
docker compose version
```

If either of those says "command not found", install Docker first. Docker's own
instructions for your distribution are the ones to follow; the packages named
`docker.io` in some distributions are old and will not work.

---

## Install

### 1. Get the code

```bash
git clone https://github.com/YosemiteCrew/openrunic.git
cd openrunic
```

### 2. Install it

```bash
cargo ops setup
```

That is the whole install, and it is one command because each step of it can
fail in a way worth naming. It checks your prerequisites and reports all of them
together, rather than letting you find the fourth problem one five-minute build
after fixing the third. It writes a `.env` from `.env.example` with a generated
password for each of the two database roles and a generated session key, readable
only by you. It builds
the images, starts the stack, waits for every container to report healthy, and
then counts the patients and the appointments in the database, because "the
containers started" and "the practice can book somebody in" are not the same
claim. At the end it prints where to reach the application and how to sign in.

It never prints a secret, and it never replaces a value that is already in `.env`.
So it is safe to run again when a release needs a setting that your `.env` does
not have: it adds what the containers cannot start without. A password that your
database knows is the exception. A new one would lock everybody out, so it stops
and says what to put there. It does not upgrade a practice that is in use. When the
release would change the database it stops, and [Upgrades](#upgrades) is the way.
When a later release has changed the database already, it stops as well, and says
how to go on.

The first run takes a while, because it compiles the application from source,
and it prints a lot on the way.

### 3. Or drive Docker Compose yourself

The stack underneath is plain Docker Compose, so a machine with no Rust on it
can run openrunic without the installer. Four values have no default and compose
refuses to start without them: `SESSION_COOKIE_SECRET`, the key the web
application seals its session cookie with, `POSTGRES_PASSWORD`, the password of
the owner of the database, and the name and password of the database role the API
connects as. That refusal is deliberate. A default would be a key that
everybody can read in this repository, and a stack that will not come
up and names the variable it wants is a much shorter afternoon.

```bash
cp .env.example .env
chmod 600 .env
openssl rand -hex 32    # once per `generate-me` in the file
docker compose up --build
```

Three keys carry that `generate-me` sentinel: `POSTGRES_PASSWORD`,
`OPENRUNIC_DB_APP_PASSWORD` and `SESSION_COOKIE_SECRET`. Replace all three before
starting, each with a value of its own. The web application does not start with
the sentinel. The database would, and it is a word that is published here. Once it
has, it knows that word as its password, whatever `.env` says later:
[Security](#security) has how to change it in both places. Every other value in the
file already has a working default, and each one says what it is for.

You are waiting for these lines:

```
migrate  | migrations applied
migrate  | seed complete
api      | openrunic-api listening on port 4000
```

Then open **http://localhost:3000** in a browser on that machine.

How long it takes, measured on a machine with 4 cores:

|                                                       | Time                       |
| ----------------------------------------------------- | -------------------------- |
| First run, compiling everything from source           | about a quarter of an hour |
| Starting a stack that is built, until it is all there | half a minute              |

Almost all of the first run is compilation. Later starts reuse the built images.
With 2 cores, plan for twice that.

### What you get

A demo practice, so the software has something in it on the first day:

- one practice with five sites
- twenty invented patients, with charts, appointments, results and claims, in the
  middle of a working day
- sixteen people on the staff

Every name in it is obviously fake ("Testina Patientsson", "Placeholder Mutual
Health"). None of it is real patient information, and it never will be.

To start with an empty database instead, set `OPENRUNIC_SEED=never` in `.env`
before the first start, and [put your own practice in](#begin-with-a-practice-of-your-own).
With `OPENRUNIC_ENV=production` in the same file, the first start stops until you
have. If you change your mind, set it to `if-empty` and run `docker compose up -d`.
The demo practice is only ever added to a database that has no practice in it, so
once there is one, this setting has no effect.

The patient portal is not part of the stack yet. It is a program of its own, and
[`crates/portal/README.md`](../crates/portal/README.md) says how to run it from the
source.

### Signing in

**http://localhost:3000** is the public front page and loads without a session.
Ask for anything clinical, the schedule or a chart or the billing screens, and
you are redirected to a sign-in screen instead, carrying where you were headed
so that is where you land afterwards.

That screen has two ways in:

- **At the identity provider of your practice**, once you have configured it. See
  [Security](#security). That is the way for everybody who works in a practice.
- **As somebody of the demo practice**, with a button for each of them, when
  `.env` says `OPENRUNIC_DEMO_MODE=true`. Run `docker compose up -d` after you
  have set it.

**Until one of the two is set, nobody can sign in to the staff screens.** The page
then has a field for a token and accepts none. That is on purpose: a way in that
is open unless somebody closes it is how a demo account ends up in a real clinic.
With `OPENRUNIC_DEMO_MODE=true` anybody who can reach the page can be anybody, so
it is for trying openrunic out, and [Running a public demonstration](demo.md) says
what else to know about it.

The API accepts six demo tokens directly for as long as no identity provider is
configured. Put one of these in an `Authorization: Bearer` header on a request to
port 4000:

| Token               | Who they are                                        |
| ------------------- | --------------------------------------------------- |
| `dev-clinician-a`   | Dr. Adaeze Okafor, a clinician                      |
| `dev-frontdesk-a`   | Front desk                                          |
| `dev-biller-a`      | Billing                                             |
| `dev-auditor-a`     | Audita Trailmore, reads the audit trail and no more |
| `dev-stockkeeper-a` | Stocka Shelfward, runs the stockroom and counts it  |
| `dev-readonly-a`    | Reada Overlook, reads everything, writes nothing    |

The last three exist so that the jobs that are not an administrator's can be
done without one. Reviewing who opened which chart, reconciling a physical count
against the ledger, and looking without touching are each a separate grant.

These are not passwords and they are not secret. They are in the source code,
and they exist so the demo practice can be looked at. See [Security](#security).

### Begin with a practice of your own

The demo practice is for trying openrunic out. For a practice of your own, start
with an empty database: set `OPENRUNIC_SEED=never` in `.env` before the first start.
No page makes the first practice yet, so you write it into the database yourself,
once. Save this as `practice.sql`, with your own names in it:

```sql
BEGIN;
SET LOCAL timezone = 'UTC';
WITH practice AS (
  INSERT INTO "Organisation" ("id", "slug", "name", "timezone", "updatedAt")
  VALUES (gen_random_uuid(), 'riverside', 'Riverside Family Practice', 'America/Chicago', now())
  RETURNING "id", "timezone"
), site AS (
  INSERT INTO "Facility" ("id", "tenantId", "name", "code", "timezone", "updatedAt")
  SELECT gen_random_uuid(), "id", 'Riverside Clinic', 'MAIN', "timezone", now() FROM practice
  RETURNING "id"
), person AS (
  INSERT INTO "User" ("id", "tenantId", "email", "givenName", "familyName", "status", "updatedAt")
  SELECT gen_random_uuid(), "id", 'admin@example.org', 'Exampla', 'Newcomer', 'ACTIVE', now() FROM practice
  RETURNING "id"
), works_at AS (
  INSERT INTO "UserFacility" ("id", "tenantId", "userId", "facilityId", "isPrimary", "updatedAt")
  SELECT gen_random_uuid(), practice."id", person."id", site."id", true, now() FROM practice, person, site
), roles AS (
  INSERT INTO "Role" ("id", "tenantId", "key", "name", "isSystem", "updatedAt")
  SELECT gen_random_uuid(), practice."id", one."key", one."name", true, now()
  FROM practice, (VALUES
    ('admin', 'Administrator'),
    ('clinician', 'Clinician'),
    ('front-desk', 'Front desk'),
    ('biller', 'Biller'),
    ('stock-keeper', 'Stock keeper'),
    ('auditor', 'Auditor'),
    ('read-only', 'Read only')
  ) AS one ("key", "name")
  RETURNING "id", "key"
), first_role AS (
  INSERT INTO "RoleAssignment" ("id", "tenantId", "userId", "roleId", "updatedAt")
  SELECT gen_random_uuid(), practice."id", person."id", roles."id", now()
  FROM practice, person, roles WHERE roles."key" = 'admin'
)
SELECT practice."id" AS tenant, person."id" AS sub, site."id" AS facilities FROM practice, person, site;
COMMIT;
```

The code of the site is short. Staff see it where there is no room for the name. A
time zone is written as `America/Chicago` or `Europe/Berlin`. The seven roles are
the ones to choose from when a colleague is added. Then run it:

```bash
docker compose exec -T postgres psql -U openrunic -d openrunic -v ON_ERROR_STOP=1 < practice.sql
```

It answers with three numbers: your practice, its first administrator and its first
site. Your sign-in server has to send them, and
[Security](#what-your-sign-in-server-has-to-say) says how. From then on that
administrator adds sites and colleagues under **Admin**.

A colleague who was added there needs an account at your sign-in server as well, with
the same role in it: what somebody may do is what the sign-in server says.

No page adds an insurer yet, and without one nobody can record the policy of a
patient. Write each of them into the database the same way:

```sql
BEGIN;
SET LOCAL timezone = 'UTC';
INSERT INTO "Payer" ("id", "tenantId", "name", "x12PayerId", "updatedAt")
SELECT gen_random_uuid(), "id", 'Placeholder Mutual Health', 'PMH01', now() FROM "Organisation";
COMMIT;
```

The code after the name is the one that claims to this insurer are addressed with.
The policy of a patient is recorded through the API, at `POST /bff/v0/coverage`. The
staff app shows the policies, and a page to add one is still to come.

---

## Everyday operation

### Starting and stopping

```bash
docker compose up -d      # start, in the background
docker compose stop       # stop, keeping all data
docker compose down       # stop and remove the containers, keeping all data
docker compose ps         # what is running
docker compose logs -f    # watch what it is doing
```

`docker compose down` is safe. Patient data lives in a Docker volume called
`openrunic-pgdata`, which survives everything except the one command in the next
paragraph.

**The one dangerous command** is `docker compose down --volumes`. That deletes
the database. There is no confirmation prompt and no undo.

**There is one `api` container for an installation, and never two.** Who is busy
with which record is known inside that program only. Two people who send the same
prescription, or open the same visit by video, at the same moment take turns
there. A second container would not know of the first, and the pharmacy could get
the prescription twice.

### Is it healthy?

```bash
docker compose ps --all
```

Every row should say `Up` and `(healthy)`. The `migrate` container is the exception.
It does its job at startup and stops, so it is meant to say `Exited (0)`. Without
`--all` it is not in the list.

---

## Backups

**A backup that has never been restored is a guess.** openrunic's backup tool
therefore ships with a verifier, and the verifier is the part that matters.

### Take a backup

```bash
cargo ops backup
```

This writes two files into `./backups`:

- `openrunic-<timestamp>.dump` - the database
- `openrunic-<timestamp>.manifest.json` - what was in it

The manifest is what makes the backup checkable. It records how many rows were
in each table, which database version wrote it, a checksum of the archive, and a
fingerprint of one patient's entire chart.

**Two things are not in it.** One is your `.env`. Keep a copy of that file somewhere
safe, because it holds the passwords of the database. The other is the files behind
documents, such as a scanned letter. openrunic keeps where a file is and its
checksum, and not the file. Back up the place where they are at the same time.

### Prove the backup works

```bash
cargo ops verify-backup
```

This restores the backup into a **separate scratch database** - your live data is
not touched - and then compares what came back against the manifest: every table's
row count, the migration history, and that patient's chart, field by field.

Run this after every backup. It takes about as long as the backup did. A backup
that fails this check is not a backup, and you want to find that out on a quiet
Tuesday rather than during an outage. One that passes gets a third file,
`openrunic-<timestamp>.verified`. An upgrade looks for it, and at the backup itself,
which must not have changed since. When a later check of the same backup fails or
breaks off, that file is gone again until one passes.

### Restore

To restore over the live database, replacing everything currently in it:

```bash
cargo ops restore --yes && docker compose restart api
```

What was written after the backup is not in it, and people can work until the
moment it takes over. If they still can, stop them first with
`docker compose stop web api`, and start both again afterwards.

The backup is restored beside the live database and takes its place only when all
of it is there. If anything goes wrong before that, the live one is as it was. The
database it replaced is kept under a name with the date in it, for whatever you
still need from it. The command says that name, and how to delete it. Until you do,
the disk has to hold both.

Without a name this takes the newest backup. To bring back another one, name its
manifest. The timestamp in it is in universal time:

```bash
cargo ops restore backups/openrunic-<timestamp>.manifest.json --yes
```

A backup does not hold the rights of the database role that the API connects as.
The restore gives them back, with the `migrate` image, and changes nothing else in
what it has restored. It builds that image before it replaces anything. That is quick
as long as Docker has kept the last build. When it has not, the restore needs the
internet and takes as long as an install.

**A backup from another release** comes back as that release left it. When your release
has changed the database since, it cannot use that backup yet. Then the restore ends
with 3 and not with 0, and the command above does not go on. You have the choice:

- To go on with your release, run `cargo ops upgrade`, as for every
  [upgrade](#upgrades). It wants a verified backup of today first, and says so.
- To go back to the release of the backup, follow
  [RELEASING.md](../RELEASING.md#rolling-back-a-release).

A script can go by how the restore ended:

| It ends with  | What that means                                                                                                                 |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| 0             | Your release can go on with the data                                                                                            |
| 3             | An earlier release left it. Yours can go on after an upgrade                                                                    |
| 4             | A release left it that yours does not know, mostly a later one. Check that one out and run `docker compose up --detach --build` |
| anything else | Something went wrong, and it says what                                                                                          |

Afterwards, sign in and open a patient. That the containers run does not mean that
somebody can work. Then, as an administrator, open **Admin**, **Audit trail**, and press
**Check the hash chain**. It says whether every entry it has read is as it was written.

To restore beside the live database, so you can look before committing:

```bash
cargo ops restore --into openrunic_check
```

That ends with 0 when all of it is there, whichever release left it.

Measured on the demo practice (1,467 rows, 65 tables): the backup takes 0.4
seconds, verifying it takes 0.7 seconds, and restoring takes 0.7 seconds. A real
practice of a few thousand patients takes minutes rather than seconds, scaling
with data volume rather than with table count.

The target openrunic holds itself to is **fifteen minutes from a destroyed
database to a working one**. On every change CI restores a backup of the demo
practice into a new database and compares the two, and fails if that alone takes
longer.

### Where backups should live

By default they land in `./backups`, next to the code, which is **on the same
disk as the database**. That is fine for testing and wrong for real use: one
failed disk takes both.

Make a folder on a different disk, and set `OPENRUNIC_BACKUP_DIR` in `.env` to its
path. `cargo ops backup` does not make one outside the installation: when the disk
is not mounted, it stops and says that the folder is not there. So make it below the
place where the disk is mounted, and not that place itself. Each installation needs a
folder of its own, because the newest backup in it is the one that counts.

Copy those files somewhere else entirely - another building, or an object store -
on a schedule. Backups older than `OPENRUNIC_BACKUP_RETAIN_DAYS` (30 by default)
are deleted, but only ever right after a new backup has succeeded, so a run of
failures cannot quietly age out your last good copy. The newest one that you have
verified and that is still whole stays, however old it is. So does a verified one that
cannot be read just then, and `cargo ops backup` names the file: look at that disk.

---

## Upgrades

**From 0.5.0?** Follow
[Before you upgrade from 0.5.0](releases/0.6.0.md#before-you-upgrade-from-050) first.
That version does not have the commands below yet.
[Before you upgrade from 0.6.0](releases/0.7.0.md#before-you-upgrade-from-060) is for
everybody.

```bash
cargo ops backup && cargo ops verify-backup &&
  git pull &&
  cargo ops upgrade
```

`cargo ops upgrade` without `--apply` is a dry run. It changes nothing. It tells you which
database changes are pending and, importantly, whether they can be applied while people are
working. When it says that the release waits for a setting, `cargo ops setup` makes
that one, or says what to do about it, and leaves the rest of `.env` alone.

When you agree with what it says:

```bash
cargo ops upgrade --apply
```

This compiles the new release first. That takes as long as the first
install did, and your version keeps running meanwhile.

Afterwards, sign in and open a patient. The upgrade is complete when the containers
answer, and that does not mean that somebody can work.

**An upgrade will not start without a backup behind it.** When the database holds
rows, the newest backup in `OPENRUNIC_BACKUP_DIR` has to be whole, verified and
less than a day old. The upgrade does not take it for you, on purpose: a backup
taken by the thing that is about to change the database is a backup nobody has
verified. A brand-new install with an empty database is exempt, because there is
nothing to lose yet.

**Most upgrades need no quiet hour.** Most releases only add to the database - a new
column, a new table - and the running version simply ignores that. So the upgrade
applies the change while people work, and replaces the containers afterwards. For as
long as that takes, the pages say that openrunic cannot be reached. It is about as
long as a restart.

**Some upgrades cannot work that way.** If a release removes or narrows
something, the version that is currently running would break the moment the
change lands. `cargo ops upgrade` detects this, refuses the live path, and tells
you. For those:

```bash
docker compose stop web api &&
  cargo ops backup &&
  cargo ops verify-backup &&
  cargo ops upgrade --apply --force
```

The order matters. Whatever somebody writes after the backup is not in it, so
nobody can write any more when it is taken. When a step fails, the ones after it do
not run. If that is the backup or its check, or the last step says that nothing has been
applied, `docker compose start api web` brings back the version you had. The last step
starts the new one, and says how to go on if it fails.

Do that outside clinic hours. The release notes will say when it is needed; it
is rare, and it is never a surprise. Such an upgrade does not go on without a
verified backup of the last day, whatever else you type.

If the database change fails, the previous containers have not been replaced, and what was
applied before the failure stays. The command says whether the previous version can go on with
that. If the new containers do not become healthy after it, they have taken the place of the
previous ones already: `docker compose logs api web` says why, and
[RELEASING.md](../RELEASING.md#rolling-back-a-release) has the way back.

---

## When something breaks during clinic

openrunic is built to fail visibly rather than silently.

If the database becomes unreachable while staff are working, a **red banner**
appears across the top of every screen: _"Read-only: records cannot be saved"_,
followed by what has happened and what to do instead. It cannot be dismissed,
because a clinician who closes it and keeps typing loses that note. It clears by
itself, within a few seconds, when the database comes back.

If the whole server becomes unreachable, the banner says _"Cannot reach
openrunic"_ instead, and keeps retrying on its own.

The two messages are different on purpose, because the situations call for
different actions: in the first, the screens still work and staff should write on
paper; in the second, nothing loads at all.

If a screen ever fails outright, staff see a short explanation and a reference
code to quote - never a blank page and never a stack trace.

Staff should keep working on paper while the banner is up, and enter it
afterwards. Anything already on screen stays readable.

---

## Security

Read this section before openrunic sees a real patient.

**Configure an identity provider before this holds a real record.** Until you
do, the tokens above are published in the source, and anyone who can reach port
4000 can read and change everything. With `OPENRUNIC_DEMO_MODE=true` so can
anyone who can reach port 3000. Setting `OIDC_ISSUER`,
`OIDC_AUDIENCE` and `OIDC_JWKS_URI` makes the API verify real tokens, and
`OIDC_CLIENT_ID` with `OIDC_REDIRECT_URI` gives staff a sign-in that redirects
to your provider. See `.env.example` for the full list, and
[below](#what-your-sign-in-server-has-to-say) for what its tokens have to say.
Without them, openrunic must only run on a machine that only you can reach.

The API refuses a half-set group on purpose: `OIDC_ISSUER`, `OIDC_AUDIENCE` and
`OIDC_JWKS_URI` are set together or not at all, because an issuer with no key
set would otherwise leave the stack quietly on the demo tokens while looking
configured. `OIDC_JWKS_URI` begins with `https://`, or with `http://` on your own
network: a name without a dot such as `identity`, one that ends in `.local` or
`.internal`, or a private address such as `10.0.0.5`. With any other address the
API does not start, and names the setting. All of these are read when a container
starts, so changing one means `docker compose up -d` and not a rebuild.

The sign-in for staff needs `https://` on your own network as well, both in
`OIDC_ISSUER` and in the addresses that your provider publishes. Otherwise it is
not offered, or nobody is sent there, and the log of the `web` container says why.
The certificate has to come from a public authority: the images know no others.

**An application of your own needs to be on a list.** The staff application asks
the API from its own server, so there is nothing to set for it, whatever address
people reach it at. A page of your own that calls the API from the browser is
answered only when its address is in `OPENRUNIC_ALLOWED_ORIGINS`: exactly as the
browser shows it, comma separated if there is more than one, for example
`OPENRUNIC_ALLOWED_ORIGINS=https://app.example.org`. Run `docker compose up -d`
after changing it.

**Do not put it on the internet.** Without an identity provider, a reverse proxy
with a password in front does not help either. The gap is not the front door; there
is no lock on any of the rooms. With one, this is still an early version, and the
note at the top of this page holds.

**The database port is not published**, deliberately. Postgres is reachable only
from the other containers. Backups work through the container, so there is no
reason to open it, and you should not.

**Change the passwords that came with it.** The stack refuses to start with no
`.env` at all, but the database starts quite happily with `POSTGRES_PASSWORD`
still set to the `generate-me` sentinel that ships in `.env.example`, which is a
string published in this repository. Before the first start, `cargo ops setup`
replaces each of them with a generated one, and `openssl rand -hex 32` does the
same by hand.

After it, a new value in `.env` alone locks everybody out, because the database
keeps the password it was made with. The file and the database need the same new
ones. Write them into `.env` first, as `POSTGRES_PASSWORD` and
`OPENRUNIC_DB_APP_PASSWORD`, because Docker Compose does nothing at all while one of
them is missing there. Then tell the database. This asks for each of them and shows
neither:

```bash
docker compose up -d postgres
docker compose exec -it postgres psql -U openrunic -d openrunic
```

```sql
\password openrunic
\password openrunic_app
```

After that, `docker compose up -d` starts the rest with the new ones. This works as
well when nobody knows the old ones, because it does not leave the container of the
database.

**Keep the containers non-root.** They already are - everything runs as an
unprivileged user with id 10001. If you bind-mount a directory into a container,
it has to be readable by that id. The API and the migration step have no shell in
their images either: `docker compose exec api openrunic-api health` asks the
server whether it is well, and everything else is in `docker compose logs`.

**The API connects as its own database role, and it matters that it is not the
owner.** Every table carries a row-level security policy that filters on the
organisation the connection declared, and those policies are the last line of
tenant isolation: the one that still holds when something above it goes wrong. A
Postgres SUPERUSER bypasses them entirely, silently and completely, and
`POSTGRES_USER` is a superuser because that is what the official image's initdb
creates. So the API uses `OPENRUNIC_DB_APP_USER`, created on a first run by
`ops/postgres/initdb/10-app-role.sql`. The `migrate` container gives it what it
needs when it has nothing yet, and takes away what it must never have. That container
keeps the owner, because it creates tables and the API must not be able to.

That script runs once, on an empty data directory. **A stack upgrading a volume
that already exists has to create the role by hand**, because initdb will not
run again. Until somebody has, the log of the `migrate` container ends with a
warning that the role does not exist. Open a psql session on the running
database:

```bash
docker compose exec -it postgres psql -U openrunic -d openrunic
```

Create the role without a password, then set one with psql's own `\password`.
That is not fussiness: `\password` prompts, hashes the value in the client, and
sends only the hash, so the plaintext reaches neither your shell history, nor the
server log, nor this page.

```sql
CREATE ROLE openrunic_app LOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE INHERIT;
GRANT CONNECT ON DATABASE openrunic TO openrunic_app;
\password openrunic_app
```

Then put the same value in `OPENRUNIC_DB_APP_PASSWORD` and run
`docker compose up -d`. That runs `migrate` again, which gives the new role its
rights, and starts the API with the new password.
[`crates/database/README.md`](../crates/database/README.md) has the query that
verifies it worked.

### What your sign-in server has to say

openrunic keeps no passwords, and no list of who may do what. Both come from your
sign-in server, in the access token. That has to be a signed one, a JWT, and these
are the claims that openrunic reads:

| Claim               | What it says                                                                                                                                                                                                           |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `iss`, `aud`, `exp` | The address in `OIDC_ISSUER`, the name in `OIDC_AUDIENCE`, and how long the token counts                                                                                                                               |
| `sub`               | The number that this person has in openrunic                                                                                                                                                                           |
| `tenant`            | The number of the practice                                                                                                                                                                                             |
| `roles`             | A list of what they do: `admin`, `clinician`, `front-desk`, `biller`, `stock-keeper`, `auditor`, `read-only`. Without one, nothing opens                                                                               |
| `facilities`        | A list with the numbers of the sites they work at. An `admin` needs none and has all of them                                                                                                                           |
| `purpose_of_use`    | Why they open records, for the audit trail: `TREAT` for care, `HPAYMT` for billing, `HOPERAT` for running the practice, `HCOMPL` for an audit, `HQUALIMP` for quality. Without it the trail says `TREAT` for everybody |

**Most servers have a `sub` of their own for everybody, so this needs a rule there.**
With a number that nobody in the practice has, people can look and cannot sign or
write in their name. With the number of a practice that is not there, every list is
empty, and everything else says that openrunic does not have this practice.

For a patient who signs in to the portal, `roles` is `patient-portal`, `actor_type` is
`patient`, `scope` has `patient/*.read`, and both `sub` and `patient` are the number of
their record. The portal also has to be switched on in that record.

The roles that openrunic shows under **Admin**, **Users and roles** are there to be
looked at. What somebody may do is what the token says.

The numbers stand in the addresses: open a colleague, a site or a patient, and it is
the last part. This lists those of the staff as well:

```bash
docker compose exec -T postgres psql -U openrunic -d openrunic -c 'SELECT "id", "givenName", "familyName", "email" FROM "User"'
```

### Encryption

openrunic speaks plain HTTP, and what goes over your network has to be encrypted
before it holds a real record. Put a web server with a certificate in front of port
3000, and let people use its address.

That is not only advice. The browser keeps a session only when it came over
`https://`, or from the same computer as `http://localhost:3000`. So nobody can sign
in from another computer without it. `OIDC_REDIRECT_URI` is the address that people
use, with `/auth/callback` behind it.

Until then only the computer it runs on can reach openrunic, because `.env` says
`BIND_ADDRESS=127.0.0.1`. That is right for a web server on the same computer. If
yours is on another one, write the address that this computer has on your own
network there, and run `docker compose up -d`. An installation that began with
0.6.0 or an earlier release does not have this line, and everybody who can reach the
computer can open both ports. Add the line there too.

openrunic does not encrypt what is stored either. Encrypt the disk that Docker keeps
its volumes on, and the place where the backups go.

---

## An assistant, if you want one

openrunic comes without an assistant, and is complete without one. Nothing in it
waits for one, and no screen keeps a place for it. A practice that wants one names
a model that answers for it, and openrunic sends nothing to anybody else.

The simplest arrangement keeps everything in the building: a model on a server of
your own that speaks the usual chat-completions format. Three lines in `.env`, and
`docker compose up -d`:

```bash
OPENRUNIC_AGENT_BASE_URL=http://models.clinic.internal:8000/v1
OPENRUNIC_AGENT_MODEL=the-name-your-server-gives-it
OPENRUNIC_AGENT_APPROVAL_SECRET=   # openssl rand -hex 32
```

Not every model can do what the assistant needs. This asks yours thirty questions made
of invented words, and says whether the assistant can run with it:

```bash
OPENRUNIC_AGENT_BASE_URL=http://models.clinic.internal:8000/v1 \
OPENRUNIC_AGENT_MODEL=the-name-your-server-gives-it \
  cargo run --release --package openrunic-agent --bin openrunic-agent-conform
```

An address counts as one in the building when it is a private one, such as
`192.168.1.20`, or a name that has no dot in it or ends in `.internal` or
`.local`.

**A model that somebody else runs for you receives health records.** So its
address and its key are not enough. The assistant starts only when you have also
said which agreement covers it, who in your practice answers for it and what it
charges:

| Setting                                                                                                                                          | What it is                                                                                                |
| ------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------- |
| `OPENRUNIC_AGENT_API_KEY`                                                                                                                        | The key of the endpoint, if it wants one                                                                  |
| `OPENRUNIC_AGENT_PROVIDER`                                                                                                                       | `openai-compatible`, which is the default, or `anthropic`                                                 |
| `OPENRUNIC_AGENT_PHI_EGRESS`                                                                                                                     | `configured-baa` for a remote endpoint. `none` says that nothing leaves                                   |
| `OPENRUNIC_AGENT_PHI_EGRESS_AGREEMENT`                                                                                                           | The agreement you have signed with whoever runs it                                                        |
| `OPENRUNIC_AGENT_PHI_EGRESS_RESPONSIBLE_PARTY`                                                                                                   | Who answers for it                                                                                        |
| `OPENRUNIC_AGENT_INPUT_PRICE_CENTS`, `OPENRUNIC_AGENT_OUTPUT_PRICE_CENTS`                                                                        | What it charges for a million tokens that the model reads, and for as many that it writes, in whole cents |
| `OPENRUNIC_AGENT_DAILY_BUDGET_CENTS`, `OPENRUNIC_AGENT_MONTHLY_BUDGET_CENTS`                                                                     | Where the practice stops for the day (2000) and for the month (40000)                                     |
| `OPENRUNIC_AGENT_FALLBACK_BASE_URL`, `OPENRUNIC_AGENT_FALLBACK_MODEL`, `OPENRUNIC_AGENT_FALLBACK_API_KEY`, `OPENRUNIC_AGENT_FALLBACK_PHI_EGRESS` | A spare endpoint. It is refused unless records leave for it as they do for the first, and not asked yet   |

When something is missing, the log of the API says what, and everything but the
assistant works as before.

The two budgets are for the whole practice. Its patients share one half of each,
so that they cannot use up what the staff needs. What was spent is counted by the
API while it runs: a restart begins again at nothing, so set a limit with the
provider as well. Where an endpoint does not say how much it has read and written,
that is estimated on the high side, and a budget is used up sooner. A model on a
server of your own costs nothing here unless you name a price for it.

The answers can be read aloud. The device does that, or a voice service of yours
in its place, which then gets the words of every answer that is read: see "Hosted
Voice" in `.env.example`. Dictation uses what the browser brings along. A dictation
service of your own has to be added in the code of the API, and there is no setting
for it.

---

## Troubleshooting

### `docker compose up` says "permission denied" talking to Docker

Your user is not in the `docker` group.

```bash
sudo usermod -aG docker "$USER"
```

Then log out and back in - a new terminal is not enough.

### The build fails with "no space left on device"

Docker has filled the disk. See what it is using and reclaim it:

```bash
docker system df
docker system prune
```

### The `migrate` container fails and everything else refuses to start

That is the design: the API and web containers are not allowed to start against
a database whose schema is wrong.

```bash
docker compose logs migrate
```

The last few lines say why. The two common causes are that the database is not
accepting connections yet (the container retries for a minute, then gives up -
try again on a slow machine), and that `POSTGRES_PASSWORD` in `.env` was changed
after the database was created. A password change after first start does not
change the password Postgres already has. Either put the old one back, or tell the
database the new one as [Security](#security) shows.

If those lines are a warning that a role does not exist, `migrate` itself has
succeeded, and it is the API that cannot connect until somebody has made that
role. [Security](#security) says how. If they name a migration, or refuse a role
or a table, [`crates/database/README.md`](../crates/database/README.md#setting-up-a-database)
says what to do.

### The page loads but there are no patients in it

The demo practice is left out when `OPENRUNIC_SEED` is `never`. Set it to
`if-empty` in `.env` and start again. Nothing has to be deleted for that:

```bash
docker compose up -d
docker compose logs migrate    # says what it did about the demo practice
```

It is never added next to a practice that is already there.

### A red banner says records cannot be saved

The application cannot reach the database.

```bash
docker compose ps --all
docker compose logs postgres --tail 50
```

Usually the postgres container has stopped or is restarting. `docker compose up
-d postgres` brings it back, and the banner clears within a few seconds on its
own. Staff do not need to reload anything.

You can check the same thing yourself at any time:

```bash
curl -s http://localhost:4000/readyz
```

`{"status":"ok"}` means the API can reach the database. `503` with
`"degraded"` means it cannot - which is exactly what puts the banner on screen.

### Everything is slow

Check whether the machine is short of memory:

```bash
docker stats --no-stream
```

If postgres is at its memory limit, raise `POSTGRES_MEMORY_LIMIT` in `.env` and
restart. The defaults assume an 8 GB machine.

### I need to start completely over

```bash
docker compose down --volumes --remove-orphans
docker compose up --build
```

This deletes the database. Take a backup first if there is anything in it you
want.

---

## Getting help

When you report a problem, include:

- what you typed and what came back
- `docker compose ps --all`
- `docker compose logs --tail 100`

**Never include a screenshot or a log containing real patient information.** If
you have to show a record, use one of the demo patients.
