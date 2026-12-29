# `openrunic-api-assistant`

The assistant, as the apps reach it: which tools somebody has, a turn of the conversation, what becomes of
a change it prepared, and a session for dictation.

What the assistant is and what it may do is decided in [`openrunic-agent`](../agent/README.md) and
[`openrunic-agent-tools`](../agent-tools/README.md), and why is in [ADR-0005](../../docs/adr/0005-agentic-layer.md)
and [ADR-0006](../../docs/adr/0006-patient-agent-surface.md). How a group of routes is written is in the
README of [`openrunic-api-core`](../api-core/README.md). This one only says what is particular here.

| Route                                       | What it does                                          |
| ------------------------------------------- | ----------------------------------------------------- |
| `GET /bff/v0/agent/tools`                   | Which tools somebody has, and which model answers     |
| `POST /bff/v0/agent/turns`                  | Runs a turn, and tells what happens while it does     |
| `POST /bff/v0/agent/proposals/{id}/approve` | A person makes a change that the assistant prepared   |
| `POST /bff/v0/agent/proposals/{id}/reject`  | A person discards one                                 |
| `POST /bff/v0/agent/realtime/sessions`      | Gets what a browser needs to open a dictation session |

None of them needs a permission of its own. What somebody can do with the assistant is what they can do
without it, and each tool names the permissions it takes.

An app reads a turn as server-sent events. The data of each is a `turns::Event`, and the last one is always
`TurnFinished`.

## Putting it into a server

```rust
let this_api = ThisApi::new();
routes.extend(set_up(source, Arc::clone(&this_api), minter, &log));
let server = Server::new(database, sign_in, routes).router()?;
this_api.open(server.clone());
```

`source` finds a setting by its name. Without `OPENRUNIC_AGENT_BASE_URL` there are no routes, and that is how
openrunic comes.

## Dictation by a service

A browser that cannot recognise speech itself can send it to a service instead. No audio leaves the browser
unless the assistant is on, `minter` is there, and the settings below name the service and the agreement with
it. Otherwise the route answers 404 and the apps do not offer it.

`minter` is the part that only an operator can write: it holds the key of the service and asks it for a
session.

| Setting                                           | What it says                                                                       |
| ------------------------------------------------- | ---------------------------------------------------------------------------------- |
| `OPENRUNIC_REALTIME_ENDPOINT`                     | Where the service is, with `https` or `wss`. Without it there is no such dictation |
| `OPENRUNIC_REALTIME_PHI_EGRESS_AGREEMENT`         | The agreement that lets patient data go there. It has to be there                  |
| `OPENRUNIC_REALTIME_PHI_EGRESS_RESPONSIBLE_PARTY` | Who answers for that. It has to be there                                           |
| `OPENRUNIC_REALTIME_LANGUAGES`                    | The languages the service writes down, as BCP 47 tags with commas. One at least    |
| `OPENRUNIC_REALTIME_TURN_DETECTION`               | `server`, unless it is `manual`: who decides where a stretch of speech ends        |
| `OPENRUNIC_REALTIME_MAX_TTL_SECONDS`              | For how many seconds a credential may be good. 60, and at most 600                 |
| `OPENRUNIC_REALTIME_DAILY_SESSIONS`               | How many sessions a practice has in a day. 500                                     |

A `wss` address is for programs of an operator's own. The apps open a session over `https` only.

## Decisions

- **A tool asks this API like anybody else.** `ThisApi` gives a tool's request to the server where a request
  from the network goes in, with the credential of the person who is asking. Who they are, what they may do,
  whose chart they may open and what is written down is decided there, for every request again. This crate
  knows no other group of routes and reads no row for a tool, and it must stay that way: a shorter way would
  be one without those checks. When the tools are to ask at another address, such as that of a proxy in front of
  the API, an operator names it with `OPENRUNIC_AGENT_API_BASE_URL`, and they ask there over the network.
- **An assistant that is not set up does not exist.** Its addresses answer 404 like any other that there is
  none of, and the published document leaves them out. A refusal would say that there is something to get at.
- **A mistake in its settings stops the assistant and nothing else.** The operator reads why in the log, and
  the practice goes on.
- **The open chart that a request names can only narrow.** Where a session is confined to a chart, nobody
  looks at it.
- **A program has no assistant,** and no dictation either. A change waits for a person, and a program that
  asked for one could confirm it as well. Neither has somebody whom the sign-in calls by anything but the id
  the practice has for them, because a change says who asked for it and who confirmed it.
- **Nothing is changed in a turn.** A change is prepared, and a person makes it with a request of their own.
  What comes with it is good for this change, this input and one time. The route that makes the change checks
  the person once more.
- **A change that was made leads to whoever confirmed it.** It is asked for with the number of the request
  that confirmed it, so there is one number for both in the log and in the audit trail. Only an API at
  another address gives it one of its own. A confirmation may take a minute: who confirmed the change is
  written down before it is made, and what became of it after that.
- **Nobody is told that a change was not made when that is not known.** The answer to it can get lost after the
  change was kept. Whoever confirmed it is then asked to look at the record, and the log says why nobody knows.
- **What the model said when it failed is in the log and not in the answer.** It can hold what was asked, or
  the name of an account.
- **The events are written down here a second time.** `openrunic-agent` says what happened, and an app has to
  be able to read it back. A test holds the two against each other.
- **A session for dictation is counted before the service is asked,** and given back when nobody got it. If
  it were counted afterwards there would be no limit for those who ask at the same moment. It is written down
  before anybody gets it, and one that cannot be written down is one that nobody gets.
- **The service is told a language, a surface and a time,** and there is no field for anything else. Its
  credential goes into one answer that nothing on the way may keep, and is written down nowhere.

## Tests

They need the Postgres that the README of [`openrunic-database`](../database/README.md) describes. Each
one has a copy of the demo practice to itself, with the routes for patients and appointments beside the
assistant, and with a model that says what the test tells it to.

```sh
cargo test -p openrunic-api-assistant
```
