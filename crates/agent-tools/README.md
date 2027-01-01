# `openrunic-agent-tools`

The tools the assistant may reach, who may use which, and how far each one sees.

| Question                                                    | Entry point                                              |
| ----------------------------------------------------------- | -------------------------------------------------------- |
| Which tools are there?                                      | `catalogue::tools()`, `::staff()` and `::patient()`      |
| Which of them exist for this person?                        | `Registry::new(tools, ALLOWLIST)?.visible(&principal)`   |
| What is the model told that a tool takes?                   | `tool.parameters`, a JSON Schema                         |
| How do I run one?                                           | `tool.run(sent, &context)`                               |
| How does a tool ask the API?                                | `ApiClient`; `HttpApi` is the one that speaks HTTP       |
| It went wrong. May the turn go on?                          | `error.ends_turn()`, and `error.code()` says what it was |
| It went wrong. May the change have been made all the same?  | `error.may_have_been_done()`                             |
| A person approved a draft. How is the change made?          | `context.call(commit.into())`, as the one who approved   |
| How do I test something that runs tools, without a network? | the feature `testing`, with `testing::RecordedApi`       |

[ADR-0005](../../docs/adr/0005-agentic-layer.md) and, for the portal,
[ADR-0006](../../docs/adr/0006-patient-agent-surface.md) bind this crate. Read them first: the code
looks as if it would work just as well without most of what they decide.

## A tool asks the API, as the person

No tool is given a database, and nothing this crate is built from can open one. A tool sends the
request a screen would send, with the credential of the person who is asking. So consent, the
practice a record belongs to and the audit trail are looked after where they always are, and the
assistant is not a second door with a lock of its own.

## What is decided here

- **A tool somebody may not use is not there.** It takes a grant to their role, for the practice or
  for the portal, and every permission the tool names. A refusal would say that there is such a
  tool, so whoever runs the tools answers a name nobody was granted and a name that does not exist
  alike. What the model is told of comes from `visible`, and a tool it names is looked for in there
  and nowhere else. The first saves words. The second is the control.
- **A tool is granted once the API can answer it.** Ten more are written and wait in the catalogue without a grant,
  because an assistant that offers them could only fail. A test of `openrunic-api` runs every granted tool with the API
  there is and carries out what it prepares, so a tool and its address cannot drift apart unnoticed.
- **Nothing is repaired and nothing is cut short.** What the model sent and what a tool gives back
  are both checked. Too many rows are an error and not a shorter list, because the reader could not
  tell the two apart. A result that names another practice ends the turn, and so does one that names
  another chart where only the open one may be shown: leaving the row out would hide the defect that
  brought it here.
- **A search over many patients says what it is without.** Nobody can open every chart, and one that is closed would
  keep all the others back. So `chart.search` and `denial.triage` ask for the open ones, and `closedToThisPerson` is how
  many more there are. It has a name of its own for the model, which reads nothing else about it.
- **Beside an open chart everything is about its patient.** The visits and appointments are asked for with the number of
  that patient, so "the last visit" cannot be that of somebody else. Without an open chart every row says whose it is.
- **What is current is for the API to say.** An illness that has come back is a current problem and one that was ruled out is
  not, whatever its state says, so the brief before a visit asks with `currentOnly`. Each problem has how it goes on, and each
  medicine its last day, because a list often calls something active that is over.
- **The denials of a period are those that were decided then.** A payer decides weeks after the claim was recorded.
- **A colleague is found by name.** Nobody types a number, and a model that has to give one makes one up. "Dr." in front
  of the name is no part of it. When several have the name, the answer is who they are, and has no times.
- **A draft changes nothing.** A tool that is not a read gives back a `Draft`: what a person will
  see, which records it is about, and the request that would make the change. Nobody has made that
  request yet.
- **A draft says what it changes, as the record has it now.** The appointment that is to be moved is read first. The
  person who approves the draft sees the kind of visit and its present time, and one that is in another chart, or has
  begun or ended, is not moved here.
- **Nothing here sends anything to anybody.** The assistant sees private records and reads what
  outsiders wrote. If it could also send, an instruction hidden in a message could carry a record
  out. A tool that is named like one that sends is not accepted, and a program holding it does not
  start.
- **What can be worked out is not left to the model.** Free times are counted from the whole
  schedule. A visit level is measured by rules the practice brings, against the documentation that
  is cited and not against the level that came with it. The criteria are published by others and are
  not in this repository, so without such rules a level goes to a coder.
- **A patient is shown less.** Severity, criticality, measured values and what a clinician wrote are
  left out, and ADR-0006 says why for each. A diagnosis that was ruled out, a vaccine that was not
  given and a bill nobody has sent are left out as the portal's screens leave them out, because
  nothing else in the row would say so. One that is only suspected says so, and a medicine whose last day is over is not one
  that they are taking. When the practice has prescribed it again since, whether to take it is a question for the practice. Every row names the chart it is from, because that is what
  is compared with the chart the reader signed in to.
- **`audit.query` is in the list and nobody sees it.** It names a permission that the platform does
  not have yet. It begins to work on the day the permission does.

## Changing a tool

What a tool takes is a Rust type, and the JSON Schema the model reads is made from it. A `///` on
one of its fields becomes a sentence the model reads, and what the model reads changes what it does.
That is why the remarks there are ordinary `//` comments.

The question about a new tool is not whether it works. It is what it can reach, and who is asking.
Three tools that are certainly safe are better than ten that can be argued about.

## Testing

`cargo test -p openrunic-agent-tools`

`catalogue.rs` says a second time which tools there are, who may use them and what they take, so
that none of it changes unnoticed. `patient.rs` asks everything that matters of every tool for
patients at once. `dependencies.rs` follows everything this crate is built from and fails if there
is a database among it. The rest runs the tools against `RecordedApi`, and `HttpApi` against
something that listens on the same machine.
