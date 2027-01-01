# `openrunic-api-portal`

What a patient sees of their own chart, and how they answer the practice.

How a group of routes is written is in the README of [`openrunic-api-core`](../api-core/README.md); this one
only says what is particular here.

| Route                                       | What it does                                                    | Permission                                                         |
| ------------------------------------------- | --------------------------------------------------------------- | ------------------------------------------------------------------ |
| `GET /bff/v0/portal/patient`                | Says who has signed in                                          | `patient.read`                                                     |
| `GET /bff/v0/portal/home`                   | What is next, what is owed and what is unread                   | `patient.read`, `appointment.read`, `message.read`, `payment.read` |
| `GET /bff/v0/portal/health-record`          | Problems, medicines, allergies, vaccines, documents and results | `patient.read`, `encounter.read`, `document.read`, `result.read`   |
| `GET /bff/v0/portal/messages`               | The conversations with the practice                             | `message.read`                                                     |
| `POST /bff/v0/portal/messages/{id}/replies` | Answers one                                                     | `message.write`                                                    |
| `GET /bff/v0/portal/appointments`           | Every appointment, those to come and those that were            | `appointment.read`                                                 |
| `GET /bff/v0/portal/forms`                  | The forms somebody has filled in                                | `form.read`                                                        |
| `GET /bff/v0/portal/statements`             | What the practice has told them they owe                        | `payment.read`                                                     |

An app uses the types and the addresses, and nothing else: what the server answers at
`path::HEALTH_RECORD` is a `HealthRecordAnswer`.

## Decisions

- **No address names a patient, and neither does a query or a body.** Whose chart it is follows from who
  has signed in. There is nothing that somebody could send to get another one.
- **Three things have to agree before anybody sees anything:** that this is a patient, that they came
  through the portal, and that the chart the session is confined to is their own. Everybody else is
  refused, an administrator too, and that is written down.
- **A practice can turn the portal off for one patient,** and every request here looks whether it has. Somebody
  who has signed in already is refused as well, and the entry about it names their chart.
- **What nobody knows is `null` and never a guess.** An appointment that is not a video visit is not
  therefore in a room, a dose without its unit is no dose, and an explanation in everyday words is there
  when somebody has written one. Nobody has yet.
- **What of a chart is meant for the patient is said in one place** for every way to it: in the list of tables of
  [`openrunic-api-core`](../api-core/README.md). It leaves out what is not finished, what the staff write to each
  other, and what is for a conversation first.
- **What is not true is not shown.** A diagnosis that was ruled out, a medicine that nobody took, a
  vaccine that was not given and whatever was entered in error look like facts to somebody who reads
  them alone.
- **What was prescribed again is not said to be over.** A prescription changes nothing on the list of what somebody takes. So
  that list can have a medicine as stopped that they were told to take again last week. Such a one is `unknown`, with the
  directions and the day of the prescription. It is not `active`, because nobody writes down either when a prescription is
  over.
- **What is not so any more says that.** A medicine has its `status` and its last day, because its directions alone read as
  if it were still to be taken. The list of a practice often calls a course active that is long over, so one whose last day
  is over is finished here. It is over when that day has ended everywhere, because the evening of it is still to come in
  America when it has ended in UTC. A diagnosis that is only suspected has `isConfirmed` as `false`, and an allergy that is over
  `isCurrent`.
- **The record has no judgement in it.** How dangerous an allergy may become and what a clinician noted
  beside a diagnosis are for a conversation. Where a value is in relation to what the laboratory expects
  is said, and what that means is not.
- **A document is shown once it was filed,** and only one that is not guarded more closely. The inbox has
  what nobody has looked at, and that can belong to somebody else.
- **Statements are shown once they were sent.** One that was taken back or written off never existed for
  the patient.
- **Amounts in two currencies are not added up,** and a statement that was paid is not owed, although it
  still says what was on it.
- **A statement says what is left to pay on it by now.** The practice can record a payment without bringing the
  balance of a statement up to date, and the patient has paid it all the same. When a later statement asks for the same
  visit, `alsoOnLater` says how much of the amount that is, and the first page counts it once. That can be a credit, also
  on a statement that comes to nothing because of it.
- **A reply holds its conversation.** Nobody can close it between the question whether it is open and the
  answer. Of two replies that arrive together, the later one says when somebody wrote last, whichever is
  written down first.
- **A reply waits in the inbox of the practice.** Nobody goes through every conversation to see whether there is
  something new in it. So the reply and a task are written in one step: for whoever of the staff wrote last in the
  conversation, or for the team when there is nobody who still works here and has a lasting reason to open the chart.
  An emergency is none, and neither is a visit at a site where the practice has not put them down, with a role or as their
  own. Whoever has a role in the whole practice and no site of their own is down for every one. As long as one is open there
  is no second one for the same conversation, unless it waits with somebody who has left or has no such reason.
- **`requestsSupported` and its like are always `false`.** They say that this cannot be done here, so that an
  app does not offer it.
- **`editable` says that a patient can go on with a form.** It was drawn up for the portal, somebody has begun
  it, and it asks for nothing but words, yes or no, and one of several. With a kind of question that the portal
  has no control for the page would leave that out and look complete. The answers are saved, and the form is
  finished, where everything is that was filled in: in [`openrunic-api-forms`](../api-forms/README.md).

## Tests

They need the Postgres that the README of [`openrunic-database`](../database/README.md) describes. Each
one has a copy of the demo practice to itself.

```sh
cargo test -p openrunic-api-portal
```
