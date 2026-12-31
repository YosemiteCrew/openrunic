# `openrunic-agent`

The assistant: the loop that asks a model and runs its tools, and everything that is not left to the
model.

| Question                                             | Entry point                                                       |
| ---------------------------------------------------- | ----------------------------------------------------------------- |
| Has anybody asked for an assistant?                  | `Parts::read(source, api)?`, which is nothing when nobody has     |
| Somebody says something. What happens?               | `Assistant::new(parts).run(turn, audit)`, a stream of `TurnEvent` |
| They confirm a change it prepared, or discard it     | `assistant.approve(confirmation, &audit)`, `assistant.reject(..)` |
| Which model answers, and does anything leave for it? | `assistant.model()`                                               |
| Which tools does this person have?                   | `assistant.tools(&principal)`                                     |
| What is written down about it?                       | `AuditSink::record`, which the caller provides                    |
| Can this endpoint run it?                            | the program `openrunic-agent-conform`, or `conform::run(..)`      |
| How do I test something that asks it, with no model? | the feature `testing`, with `ScriptedModel` and `RecordedAudit`   |

[ADR-0004](../../docs/adr/0004-no-ml-runtime-in-core.md),
[ADR-0005](../../docs/adr/0005-agentic-layer.md) and, for the portal,
[ADR-0006](../../docs/adr/0006-patient-agent-surface.md) bind this crate. Read them first.

## It is off until somebody asks for it

Without an address there is no assistant, and that is not a fault: the API has no route for it, no
screen keeps a place for it, and the product is complete. There is no default endpoint, no default
model and no key to try it with. Two set-ups need no paper: an endpoint on the practice's own
network, and none.

| Setting                                        | Meaning                                                                                 |
| ---------------------------------------------- | --------------------------------------------------------------------------------------- |
| `OPENRUNIC_AGENT_BASE_URL`                     | The endpoint. Without one there is no assistant.                                        |
| `OPENRUNIC_AGENT_MODEL`                        | What the endpoint calls the model. Needed as soon as there is an address.               |
| `OPENRUNIC_AGENT_API_KEY`                      | The key of the endpoint, if it wants one.                                               |
| `OPENRUNIC_AGENT_PROVIDER`                     | `openai-compatible`, which is the default, or `anthropic`.                              |
| `OPENRUNIC_AGENT_PHI_EGRESS`                   | `none` or `configured-baa`. Only a local endpoint may leave it out.                     |
| `OPENRUNIC_AGENT_PHI_EGRESS_AGREEMENT`         | The agreement that was signed for a remote endpoint.                                    |
| `OPENRUNIC_AGENT_PHI_EGRESS_RESPONSIBLE_PARTY` | Who answers for it.                                                                     |
| `OPENRUNIC_AGENT_APPROVAL_SECRET`              | What confirmations are signed with. At least 32 characters, always.                     |
| `OPENRUNIC_AGENT_INPUT_PRICE_CENTS`            | What a million tokens cost that the model reads, in whole cents.                        |
| `OPENRUNIC_AGENT_OUTPUT_PRICE_CENTS`           | What a million tokens cost that it writes. Only a local endpoint may leave the two out. |
| `OPENRUNIC_AGENT_DAILY_BUDGET_CENTS`           | Where a practice stops for the day. 2000 unless it says otherwise.                      |
| `OPENRUNIC_AGENT_MONTHLY_BUDGET_CENTS`         | Where it stops for the month. 40000 unless it says otherwise.                           |
| `OPENRUNIC_AGENT_FALLBACK_*`                   | A spare endpoint. Refused unless it is where the first one is, and not asked yet.       |

**A remote endpoint takes two decisions**: its address with the key, and the agreement with somebody
who answers for it. One setting must not be able to start health records flowing. If the second is
missing, the assistant does not start and says why, and nothing else is affected. The same happens
without the price of its tokens, because no budget would ever be used up.

> openrunic never phones home. The software transmits nothing to the project, its maintainers, or
> any third party we choose. A deployer may configure an external inference endpoint; if they do,
> data they send to it goes to a processor **they** have contracted with, under an agreement **they**
> hold, and the product states plainly at configuration time and in the product that this is
> happening.

This crate builds every address it asks from `OPENRUNIC_AGENT_BASE_URL`, follows no redirect and
uses no proxy. `endpoint.rs` listens where it was pointed and shows that everything arrives there.
If one of those tests fails, do not loosen it.

## What is not left to the model

A model does what the last thing it read tells it to, and some of what it reads was written by people
nobody here knows. So no rule is a sentence in a prompt.

- **Two halves with nothing in common.** The first reads records, answers, and has no tool that
  prepares anything. The second prepares changes and never sees a record: all that reaches it is what
  the person said and the ids, codes, numbers and dates from what was read. An instruction hidden in a
  message can make an answer wrong. It cannot make a change.
- **What somebody may not use is not there.** The tool is not offered, and a call for it is refused
  and recorded.
- **A person makes every change.** The assistant shows what it prepared, with a signature over the
  exact input, the proposal, the person and the practice. It holds once and for fifteen minutes.
  Confirming is a request of its own, by somebody who has the permission themselves, and it goes
  through the address the screens use. When nobody knows whether a change was made, because the
  answer to it got lost or the program was started again, the person is asked to look at the record
  before they ask for it once more.
- **It says where it has it from.** What was read goes to the screen beside the answer, with the way to
  each record, so that somebody can look.
- **It ranks nobody.** No tool answers who is sicker or what is more urgent, and none may be added.
- **It stops.** A person has one turn at a time. Each half of it runs five tools at most, and then the
  model is asked once more, for its answer. After a minute it is asked nothing more, and a question that
  an endpoint did not answer is repeated for a minute at most. A practice has a
  budget for the day and one for the month, and its patients share one half of each, so that they
  cannot use up what the staff needs. When one of them is spent there is no assistant until the next
  day or month, and nothing else changes. What was spent is only in the memory of the program, so a
  restart begins again at nothing. A budget stops what begins after it is spent. Whoever has asked by
  then still gets an answer, so it can be exceeded by one turn for each of them. An endpoint that does
  not say how much it has read and written is counted high: a token for every two bytes that it was
  sent, and the longest answer that it may give.
- **It is written down.** One entry for each turn, for each call that ran and for each that was
  refused. A change that somebody confirms has two: that they confirmed it, before anything is
  changed, and after it what became of it, or that this is not known. The person stays the one who
  acted, and the assistant stands beside them. The entries hold ids, codes, numbers and hashes and no
  text, because nothing can be taken out of the trail again. What cannot be written down does not go
  on.
- **An endpoint changes nothing about the rules.** Every one is asked as if it could do the least of
  what the format has, and nothing there can change who has to confirm.

A stream of events is also what keeps a turn going. When the reader goes away and the stream is
dropped, the answer or the tool that is under way comes to its end and nothing new begins. Only then
is it known what was read and what it cost, and both are written down.

## Two formats

`anthropic` is the Messages API and `openai-compatible` the chat completions that local servers
speak. Both are read while they are written. Three things in there look as if they could go:

- **An answer counts only when the endpoint says that it is over.** Half an answer about a patient
  reads like a whole one.
- **The answer of a model goes back to it as it came**, with the parts nobody here reads. Some
  endpoints refuse a conversation in which their own words were changed.
- **An error names a status and a word from a list, and nothing an endpoint wrote.** What it writes
  can repeat the question, and the question can be about a patient.

A question that never got an answer is asked twice more, after two and four seconds or when the
endpoint says so. Once an answer has begun it is not asked again.

## Trying an endpoint

```bash
OPENRUNIC_AGENT_BASE_URL=http://localhost:8000/v1 OPENRUNIC_AGENT_MODEL=the-model \
  cargo run --release --package openrunic-agent --bin openrunic-agent-conform
```

It asks thirty questions of nine kinds, made of invented words and small numbers, and says whether
the assistant can run there and how much of the format there is.
Run it **before anybody relies on an endpoint**. It ends with `0` when the endpoint can be used, `1`
when it cannot, and `2` when there is nothing to ask or the settings are wrong.

What works only sometimes counts as missing. That matters most for the system prompt: an endpoint
that drops it answers happily, without the rules it was given.

## Testing

`cargo test -p openrunic-agent`

`turn.rs`, `approval.rs`, `budget.rs` and `audit.rs` run whole turns with a scripted model, a clock
that stands still and ids that count up. `chat.rs` and `messages.rs` cut real answers of both formats
into pieces and send them from the same machine, and `endpoint.rs` does everything an endpoint should
not do. `prompt.rs` has every word the model is told, so that none of it changes unnoticed.
`dependencies.rs` follows everything this crate is built from and fails if there is a database among
it.
