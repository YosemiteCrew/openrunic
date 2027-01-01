# `openrunic-api-exchange`

What a practice exchanges with others about a patient: the chart as a document, referrals and what came of
them, visits by video, and advice for the program that somebody orders with.

| Route                                       | What it does                                         | Permission          |
| ------------------------------------------- | ---------------------------------------------------- | ------------------- |
| `GET /bff/v0/patients/{id}/ccd`             | The chart as a document for another practice         | `patient.read`      |
| `POST /bff/v0/ccd/import`                   | Says what is in a document that has arrived          | `document.write`    |
| `GET /bff/v0/referrals`                     | The referrals, also only those still open            | `order.read`        |
| `POST /bff/v0/referrals`                    | Writes one, as a draft                               | `order.write`       |
| `GET /bff/v0/referrals/{id}`                | Reads one, with what it waits for                    | `order.read`        |
| `POST /bff/v0/referrals/{id}/send`          | Records that it was sent                             | `order.write`       |
| `POST /bff/v0/referrals/{id}/accept`        | Records that the other practice takes the patient    | `order.write`       |
| `POST /bff/v0/referrals/{id}/decline`       | Records that it does not, and why                    | `order.write`       |
| `POST /bff/v0/referrals/{id}/schedule`      | Records the appointment there                        | `order.write`       |
| `POST /bff/v0/referrals/{id}/seen`          | Records that the patient was seen                    | `order.write`       |
| `POST /bff/v0/referrals/{id}/report`        | Records the report, which closes it                  | `order.write`       |
| `POST /bff/v0/referrals/{id}/cancel`        | Calls it off                                         | `order.write`       |
| `POST /bff/v0/appointments/{id}/telehealth` | Opens a video room for an appointment                | `appointment.write` |
| `POST /bff/v0/telehealth/{id}/join`         | Gives one person their way in                        | `telehealth.join`   |
| `POST /bff/v0/telehealth/{id}/end`          | Ends the visit                                       | `appointment.write` |
| `GET /bff/v0/telehealth/{id}`               | Reads one visit                                      | `appointment.read`  |
| `GET /bff/v0/telehealth`                    | The visits, by appointment, state and time           | `appointment.read`  |
| `GET /cds-services`                         | What a program can ask while somebody orders with it | none                |
| `POST /cds-services/{service}`              | Answers such a question with cards                   | `encounter.read`    |

How a document is written and read is in [`openrunic-ccda`](../ccda/README.md), and how CDS Hooks asks and answers in
[`openrunic-cds-hooks`](../cds-hooks/README.md). How our own screens check a medicine before a prescription is in
`openrunic-api-medications`.

## Decisions

**The chart as a document**

- **It says only what is so.** Whoever receives it has never seen the patient and has nothing else to go by. A
  vaccine that was refused, a problem that was ruled out, a medicine that nobody has taken and whatever was
  entered by mistake are not in it, because in a list they look like the real ones.
- **What is not certain says so in its name.** The document has no other place for it. A problem that is not
  confirmed ends in "(not confirmed)", so nobody can copy it without that. A reaction to an allergy ends in how bad it was,
  such as "Anaphylaxis (severe)", because the criticality beside it can be "unable to assess".
- **What this practice has prescribed is among the medicines.** Often it is written down nowhere else. A prescription
  counts from its signature until it is cancelled, and two of the same medicine count once. What the list of the
  patient's medicines says about that medicine counts more. One that is on the list goes out the way it is there, and
  one that was stopped there since then was stopped. An entry that ended before the medicine was prescribed again is
  about an earlier time, so both go out.
- **A problem that has come back goes out without the day it was over.** A receiver takes a problem with an end for
  one that is over, whatever its state says.
- **A section that somebody may not see is left out, and the document and the answer both say so.** An empty
  section means that there is nothing. Each section takes the permissions that its rows take everywhere else.
  Visits at a site that is closed to whoever asks are missing one by one, and then the section says that there are
  more.
- **A code goes out with its own system, or not at all.** A receiver looks it up where it is said to be from. When
  nobody can say where that is, only the words go out. When a laboratory has codes of its own, the one of LOINC goes
  out that is next to it.
- **Results are in it when they are final.** One that is not can still turn out differently, and the document has no
  place to say that either. The section says then that more is recorded than the summary has, and never that there is
  nothing. It is the same with vital signs and the social history.
- **Words beside a number go out as well.** A laboratory that can count no further writes "<20", and 20 beside it so that
  the value can be sorted, or it marks 20 with the code `<`. Nobody has measured 20, and as a number it would be on a graph
  at the receiver. So the document has "<20". A vital sign has to stay a number, so other words, such as "seated", stand
  behind its name. When a sign contradicts the number or the code, as "<2" does beside 5, nobody knows what was measured,
  and what was recorded goes out in words. A `valueCode` beside a number that has no words counts like them.
- **What the practice has found out itself is in it as well.** The sugar in a drop of blood is with the results, and
  whether somebody has a home with the social history. The document has no place for what was found by examining
  somebody, with a questionnaire, in an image, by a procedure or in a therapy, or for how active they are.
- **A vaccine of which only the day is known goes out with that day.** It is kept as midnight in UTC, which is the evening
  before to anybody in America.
- **Its author is whoever asked for it.** The clinician whose notes it is made of has never seen it.
- **How confidential the chart is goes with it.** Whoever receives it decides by that who may open it. When a document
  arrives, the answer says how confidential its sender calls it.
- **A document that arrives changes nothing.** Which problems are on our list already, and whether this is the same
  allergy under another name, is for a person to decide. So the answer has everything that person needs, and that
  includes what could not be read and where it is, and the words of a section that has nothing else.
- **Whether the patient is one of ours is said without saying who.** Every practice has a number 1001. So of the
  numbers in a document only those of this practice are compared, and only when whoever asks may see every patient.
  For anybody else "nobody has it" could mean that somebody does. The answer has the number that was compared, because
  that of another practice can be the one of somebody else here.

**Referrals**

- **Every step has an address of its own, and records the one fact it is about.** If the state could simply be set, a
  referral could be completed without a report, and look finished on every screen.
- **The time it was sent is that of the server.** It shows how long somebody has been waiting. The other times come
  from outside, and this practice often learns them weeks later.
- **The steps are no straight line.** Some practices give an appointment without saying that they take the patient,
  and of some nothing is heard until the report comes.
- **Sent to another practice, a referral keeps no number and no appointment of the one before.** That number would
  be called about the patient, and that appointment would look like theirs. Why the one before did not take the
  patient stays, for whoever has to find the next one.
- **The report is in the chart of the patient, or it is not taken.** Whoever opens the referral follows it there. What
  was filed by mistake is no report.

**Visits by video**

- **What lets somebody in is given out once and kept nowhere.** There is no column for it, and it is in no entry of
  the trail and in no line of the log. Who has lost theirs asks for another.
- **An appointment has one room.** Two are two waiting rooms, and half of the people sit in the one that nobody looks
  at. Two requests at the same moment wait for each other before the service is asked.
- **What the service has done is written down, also while the database is busy.** It is tried again for a while. A room
  that nobody knows of is opened a second time, and nobody can end the first.
- **Rooms are for staff.** A patient may book appointments, and with that permission alone could open a room or end
  their visit for everybody in it. They come in by the link they are sent.
- **Nobody gets in after the end,** also not with a token that was asked for while somebody was ending the visit.
  The service is not relied on for that.
- **An answer about another room is refused.** With that token somebody would be in the consultation of somebody else.
- **The service is not quoted.** What it says is written for whoever set it up, and can name the room.

**Decision support**

- **It says little.** A card that is always there is not read any more on the day it matters. When a chart is
  opened, only a dangerous allergy is worth one, whatever it is to. One to latex or to peanuts is no reason to warn of a
  medicine, and is one to be told of.
- **A medicine is held against what the patient has at the moment.** That is their list and what this practice has
  prescribed, the same as in the document and in our own check. What was prescribed counts also while the list has it on
  hold, because it goes on one day. A draft that is one of our prescriptions is not held against itself.
- **Every card says what was not checked.** Otherwise "nothing found" is taken for "nothing is the matter".
- **An order without a name is compared by its code.** Many programs send nothing else, and the chart has the code too.
  An order without either, or one that only refers to a medicine somewhere else, is passed over.
- **No card is an answer about the patient.** So it is given only to somebody who looks after them, and somebody whom
  nobody knows is not found.
- **What comes with the question is not used.** The chart here counts, and not the copy that another program has
  sent along. The address of a server that comes along is written down and never asked.

## Tests

They need the Postgres that the README of [`openrunic-database`](../database/README.md) describes. Each
one has a copy of the demo practice to itself, and the video rooms are those of the test.

```sh
cargo test -p openrunic-api-exchange
```
