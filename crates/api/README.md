# `openrunic-api`

The program that serves the API. It reads its settings, puts the groups of routes together, gives them the
partners of the installation, and starts.

What a route does is in the crate of its group. What holds for all of them, and how a group is written, is in
the README of [`openrunic-api-core`](../api-core/README.md).

| Group                                             | What it is about                                                   |
| ------------------------------------------------- | ------------------------------------------------------------------ |
| [`openrunic-api-patients`](../api-patients)       | Patients, their appointments and emergencies                       |
| [`openrunic-api-clinical`](../api-clinical)       | Visits, notes, problems, allergies, vaccines, observations, growth |
| [`openrunic-api-medications`](../api-medications) | Medicines, prescriptions and their way to the pharmacy             |
| [`openrunic-api-orders`](../api-orders)           | Orders, specimens, results, imaging and the vaccine registry       |
| [`openrunic-api-inbox`](../api-inbox)             | Documents, tasks and messages                                      |
| [`openrunic-api-claims`](../api-claims)           | Coverage, charges, claims and what the payers answer               |
| [`openrunic-api-payments`](../api-payments)       | Payments, statements and what is still owed                        |
| [`openrunic-api-stock`](../api-stock)             | What is on the shelf, and which lot it leaves from                 |
| [`openrunic-api-forms`](../api-forms)             | Forms and what was filled in                                       |
| [`openrunic-api-platform`](../api-platform)       | People, roles, sites, terminology, the audit trail and quality     |
| [`openrunic-api-exchange`](../api-exchange)       | Chart summaries, referrals, visits by video and decision support   |
| [`openrunic-api-fhir`](../api-fhir)               | Everything a FHIR client can read, and the bulk export             |
| [`openrunic-api-portal`](../api-portal)           | What a patient sees of their own chart                             |
| [`openrunic-api-assistant`](../api-assistant)     | The assistant, where somebody has set one up                       |

Three addresses belong to no group: `/healthz` says that the program runs, `/readyz` that it has a database it
can work with, and `/openapi.json` is the description of every route.

## Run it

```sh
OPENRUNIC_ENV=development DATABASE_URL="postgres://openrunic_app@127.0.0.1:5432/openrunic" \
  cargo run -p openrunic-api
```

The README of [`openrunic-database`](../database/README.md) says how to make that database, and
[CONTRIBUTING.md](../../CONTRIBUTING.md#run-it-from-the-sources) has every command for one with the demo practice in
it. In development the API takes the tokens of that practice, and there are vendors for prescriptions and video that
only pretend.

| Setting                       | What it is for                                                               |
| ----------------------------- | ---------------------------------------------------------------------------- |
| `DATABASE_URL`                | The database, as the role that keeps practices apart, never as its owner     |
| `OPENRUNIC_ENV`               | `development` or `production`, which it is when nobody says anything         |
| `PORT`                        | Where it listens, 4000 when nobody says anything                             |
| `OIDC_ISSUER`                 | Who signs people in. The next two belong to it, and half of it is refused    |
| `OIDC_AUDIENCE`               | What a token has to be made out to, several with commas between them         |
| `OIDC_JWKS_URI`               | Where the keys are that tokens are signed with                               |
| `OIDC_CLOCK_SKEW_SECONDS`     | By how much the clocks may differ, 60 when nobody says anything              |
| `OIDC_AUTHORIZATION_ENDPOINT` | Where another program sends somebody to sign in. The next belongs to it      |
| `OIDC_TOKEN_ENDPOINT`         | Where that program gets its token                                            |
| `OPENRUNIC_AUTH_MODE`         | `demo-tokens` for an installation without real patients that has no provider |
| `OPENRUNIC_ALLOWED_ORIGINS`   | The addresses whose pages may ask from a browser, with commas between them   |
| `OPENRUNIC_FHIR_BASE_URL`     | What the forms of this practice are published under                          |
| `OPENRUNIC_AGENT_*`           | The assistant, see its [README](../api-assistant/README.md)                  |

Everything that is wrong with them is said at once, by name and without the value, and then it does not start. Only
what is wrong with those of the assistant stops nothing but the assistant, and the log says what it is.

`OIDC_JWKS_URI`, `OIDC_AUTHORIZATION_ENDPOINT` and `OIDC_TOKEN_ENDPOINT` begin with `https://`, or with `http://` in the
practice's own network: a name without a dot, `.local`, `.internal`, a private address or this computer. Outside
development the log says at the start when the keys come over `http://` from another computer.

`openrunic-api health` asks the server on the same computer whether it is ready and ends with 0 or 1.

## Images

Both are built from the root of the repository.

```sh
docker build -f crates/api/Dockerfile -t openrunic-api .
docker build -f crates/api/Dockerfile --target migrate -t openrunic-migrate .
```

The first serves the API. The second gets the database ready, runs before the first whenever an installation
starts, and connects as the owner of the tables.

## The API in a test

Whoever writes pages tests them against the whole API, on a copy of the demo practice that belongs to that
test alone. In `Cargo.toml`:

```toml
[dev-dependencies]
openrunic-api = { path = "../api", features = ["testing"] }
```

```rust
let api = openrunic_api::testing::start().await?;

let address = api.serve().await?; // for a client: http://127.0.0.1:…, with the token `token-of-front-desk`
let desk = api.signed_in_as("front-desk"); // or without a client
assert_eq!(desk.get("/bff/v0/patients").await.status, 200);
```

`start_on(day)` begins in the middle of the clinic day of the demonstration, and `start_with(settings)` has other
settings, such as those of an assistant. What `api` can do besides is in the documentation of
`openrunic_api_core::testing::Demo`.

## Decisions

- **An installation is one of a practice until somebody says otherwise.** Whoever forgets the setting gets the
  strict one: no demo tokens and no vendors that only pretend.
- **The tokens of the demo practice are open to everybody.** They are printed in this repository. In production the
  program takes them only when `OPENRUNIC_AUTH_MODE` asks for them, and then it says at every start, on the error
  output, that nobody is kept out.
- **What needs a partner says that there is none.** A practice has none until there is an adapter for the vendor
  it has chosen, and sending a prescription or opening a room is a 501 until then. The demo vendors never run in a
  practice: a room of theirs leads nowhere, and somebody would find out with a patient waiting.
- **The demo network takes no controlled substances.** So whoever works on the software sees how one is refused.
- **Every call to a partner is in the log**, with what was asked, how long it took, what came of it and the number
  of the request that made it, and nothing by which a patient could be known. A call that is `unfinished` never came
  to an end, and somebody has to find out what the partner has done.
- **Whoever is being served when the program is told to stop gets an answer.** It takes no new requests, finishes
  those it has begun for up to half a minute, and ends. A container has to be given longer than that:
  `stop_grace_period` in `docker-compose.yml`. The program listens for the signal before it does anything else,
  because a container loses one that nobody listens for.
- **`/readyz` asks the database and `/healthz` does not.** A program without its database answers nothing, but
  starting it again does not help. So a container is asked `/readyz`, and nothing is stopped because of it.
- **`health` is a part of the program**, because the image has nothing else in it: no shell and no other tool.
- **There is one program for an installation.** A few steps, such as a visit that two people open at once, are kept
  in order inside the program, and a second one would not know of them.

## Tests

They need the Postgres that the README of [`openrunic-database`](../database/README.md) describes.

```sh
cargo test -p openrunic-api
```

What a route does is tested in its own crate. Here is what only the whole can show. `tests/api/asks.rs` makes a
request to every route from what is published about it, and the tests ask each of them

- as somebody who has no reason to open the chart, who may not go to the site, or who works in another practice
  (`reach.rs`),
- with something in every field and every parameter that has no business there, and twice at the same moment
  (`odd.rs`),
- and then look whether the audit trail says who it was (`written.rs`).

So a route that is added next year is covered without anybody's thinking of it, except for these lines:

- `gates.rs` has a table that says which permission each route needs, and a new one has to be put there.
- When its body needs something that the document does not say, the test names the route, and `besides` in
  `asks.rs` is the place for it.
- `reach.rs` names the routes that write something new and still ask for a reason to open the chart, and
  `written.rs` those that leave nothing in the trail, or only that somebody has read something.
