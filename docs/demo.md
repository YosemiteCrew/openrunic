# Running a public demonstration

A demonstration is an ordinary installation with one setting. It runs the same images, asks the same
API and keeps its records in a real database, so what a visitor sees is what a practice gets. What is
different is who may come in: anybody, as somebody of the demo practice.

## Set it up

Follow [`docs/self-hosting.md`](self-hosting.md) up to the installation, and leave out the identity
provider. Then say in `.env` what it is, and start it:

```bash
OPENRUNIC_DEMO_MODE=true
```

```bash
docker compose up -d
```

| Setting                 | Value         | Why                                                                                   |
| ----------------------- | ------------- | ------------------------------------------------------------------------------------- |
| `OPENRUNIC_DEMO_MODE`   | `true`        | Offers the people of the demo practice on the sign-in page. It takes this word only   |
| `OPENRUNIC_SEED`        | `if-empty`    | The default. It adds the demo practice, without which there is nobody to sign in as   |
| `OPENRUNIC_AUTH_MODE`   | `demo-tokens` | The default. The API takes the tokens of these people, and says so whenever it starts |
| `OPENRUNIC_ENV`         | empty         | With `production` the demo practice is refused                                        |
| `OIDC_*`                | not set       | With an identity provider the API takes the tokens of that one, and these no longer   |
| `SESSION_COOKIE_SECRET` | a secret      | Not published anywhere, as in every installation. `cargo ops setup` makes one         |

Put a reverse proxy with a certificate in front of port 3000, and open nothing else. Visitors need no
way to port 4000: the web application asks the API from its own server.

## Start it anew every night

What a visitor changes is saved, and everybody else can see it. The demo practice is also laid out
around the day it was added on: people sit in the waiting room on that day and on no other. So a
demonstration that stays up is to be started anew every night:

```bash
docker compose down --volumes    # deletes the database, and with it all that visitors have left
docker compose up -d
```

A line for `cron` does it. Whoever is signed in at that moment stays signed in, and sees the practice as
it was at the beginning.

## What a visitor sees

They land on the public pages, which are the real ones. The sign-in page has six people to be, from
the clinician to the auditor, under a heading that says **Demonstration** and a sentence saying that
every record is invented, and that what is changed is kept for everybody to see. Inside, every screen
has a **Demo data** badge in the top bar.

No page of a demonstration asks to be found by a search engine, the public ones included. They would
compete with the real site for the same words, and teach a crawler that the canonical answer is a
sandbox.

## What it is not

**It is not a security boundary.** Anybody can sign in as anybody. That is the point of it, and it is
only acceptable because the records are invented. Never set `OPENRUNIC_DEMO_MODE` where there is a real
patient in the database.

**It is not private.** Say so if you invite people: what they type can be read by the next visitor until
the night is over.

**It is not a partner.** Prescriptions do not leave, claims are not sent, and there is no video room,
because a demonstration has no more partners than any other new installation.

## Turning it off

Take the line out of `.env` and run `docker compose up -d`. The buttons are gone, and so is every way in
until an identity provider is configured. The invented patients stay in the database, so begin with a
new one before anything real is written into it: `docker compose down --volumes`, and
`OPENRUNIC_SEED=never` in `.env`.
