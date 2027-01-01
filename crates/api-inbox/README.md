# `openrunic-api-inbox`

What waits for somebody: documents that came in, tasks, messages, and the worklist of the practice, which
has everything that is still open in one list.

| Route                                         | What it does                                     | Permission       |
| --------------------------------------------- | ------------------------------------------------ | ---------------- |
| `GET /bff/v0/documents`                       | The documents, the one received first at the top | `document.read`  |
| `POST /bff/v0/documents`                      | Records one whose bytes are stored already       | `document.write` |
| `GET /bff/v0/documents/{id}`                  | Reads one                                        | `document.read`  |
| `PATCH /bff/v0/documents/{id}`                | Corrects one                                     | `document.write` |
| `POST /bff/v0/documents/{id}/file`            | Puts it into a chart                             | `document.write` |
| `POST /bff/v0/documents/{id}/supersede`       | Says which document replaced it                  | `document.write` |
| `POST /bff/v0/documents/{id}/reject`          | Takes it out of the record, with a reason        | `document.write` |
| `GET /bff/v0/tasks`                           | The tasks, the one that is due first at the top  | `task.read`      |
| `POST /bff/v0/tasks`                          | Gives somebody something to do                   | `task.write`     |
| `GET /bff/v0/tasks/{id}`                      | Reads one                                        | `task.read`      |
| `PATCH /bff/v0/tasks/{id}`                    | Changes one, or gives it to somebody else        | `task.write`     |
| `POST /bff/v0/tasks/{id}/complete`            | Says that it is done, and what came of it        | `task.write`     |
| `POST /bff/v0/tasks/{id}/cancel`              | Calls it off                                     | `task.write`     |
| `GET /bff/v0/messages/threads`                | The threads, with patients and among the staff   | `message.read`   |
| `POST /bff/v0/messages/threads`               | Starts one                                       | `message.write`  |
| `GET /bff/v0/messages/threads/{id}`           | Reads one                                        | `message.read`   |
| `PATCH /bff/v0/messages/threads/{id}`         | Changes its subject or its kind                  | `message.write`  |
| `POST /bff/v0/messages/threads/{id}/close`    | Closes it                                        | `message.write`  |
| `GET /bff/v0/messages/threads/{id}/messages`  | What was written in it, from the beginning       | `message.read`   |
| `POST /bff/v0/messages/threads/{id}/messages` | Writes something in it                           | `message.write`  |
| `POST /bff/v0/messages/{id}/read`             | Notes that a message was read                    | `message.write`  |
| `GET /bff/v0/admin/worklist`                  | Open tasks and open referrals, sorted together   | `task.read`      |

The results that a task asks somebody to look at are in [`openrunic-api-orders`](../api-orders/README.md).

## Decisions

- **Some of it is in nobody's chart, and then there is no chart to ask about.** A fax that nobody has looked
  at, a task for the front desk and a thread among the staff are there for everybody with the permission.
  As soon as a patient is named, only whoever has to do with that patient gets at it.
- **One closed chart keeps the whole page back, unless somebody asks for what is open to them.** What a patient sends in is
  in the inbox of everybody who works here, and nobody looks after every patient. Leaving something out without a word
  would say that there is nothing else to do. With `leaveOutClosed=true` the page goes on without it, and `leftOut` says
  how many tasks and referrals that are.
- **Whoever sorts the inbox has to do with none of the patients in it.** So a document can be recorded for any
  patient of the practice and be filed into any chart, and a task or a thread can be started about anybody.
  Reading or changing it afterwards takes more, and moving a document to another chart by correcting it
  does as well.
- **Filing a document needs a chart.** Without one it would leave the inbox and arrive nowhere.
- **A document that goes into the chart of another patient leaves its visit behind.** A visit belongs to one
  patient. Whoever moves the document can name a visit of the other one in the same step. One that came with a visit
  and without a patient can only go to the patient of that visit, unless another visit is named.
- **What replaces a document has to be open to whoever says so.** To point at it is to reach into the chart
  that it is in.
- **The same bytes are kept once.** The second copy of a fax would look like a second result. What was
  replaced or rejected does not count, because sending it again is how a mistake is put right. Whoever sends
  a copy is told which document it is, unless that one is in a chart that is closed to them. Two copies that
  arrive at the same moment take turns, so one of them is a copy as well.
- **The key, the digest and the size of a document are never corrected.** They describe the bytes that are
  stored, and a digest that can be changed proves nothing.
- **A task is for a person or for a team, and never for both.** It would be in two inboxes, and each would
  leave it to the other. So a change that gives it to the other kind has to name the kind.
- **Whoever changes a task can say which version they have seen.** With `unchangedSince`, the `updatedAt` of the
  task, it is refused when somebody has changed it since then. Without it, of two colleagues who take the same
  task from their team the second takes it from the first, and neither is told.
- **A task from somebody else opens the chart of the patient it is about.** So who gave it is written down by
  the server and refused in a body, a task that somebody gave to themselves opens nothing, and handing one on
  makes whoever does that answer for it.
- **A program files nothing and ends no task.** Both say that somebody has looked at it.
- **What has left an inbox does not come back.** A task that is over stays over, and a document that was filed
  can only be replaced or rejected.
- **A thread with a patient names the chart it belongs to,** from the beginning, because the portal looks for
  it there. The chart cannot be changed afterwards: the messages name the same patient.
- **Who sent a message is whoever is signed in.** The body has no place for a name.
- **A message can end the task that it answers.** With `taskId` both happen or neither does. Of two requests
  the second can fail, and a task that stays open after its answer was sent is answered once more.
- **What a patient writes is a task for somebody.** It is for whoever of the staff wrote last in the thread, or for
  the team when there is nobody who still works here and has a lasting reason to open the chart. It is the same task
  that a reply in the portal makes. As long as it is open there is no second one for the thread, unless it waits with
  somebody who has left or has no such reason. What the staff write makes none.
- **Whoever answers can say how far they have read.** With `unchangedSince`, the `updatedAt` of the thread, an answer
  is refused when somebody has written in it since then. It would stand below words that nobody has read, and with
  `taskId` it would end the task that asks somebody to read them. A new message changes that task as well, so the step
  that completes it can say the same with the `updatedAt` of the task.
- **Reading a message twice is no mistake.** The moment is that of the first time, and the portal says so
  whenever it shows the thread.
- **The worklist says what is not in it.** Without the permission to see referrals they are named under
  `withheld`, and what there is more of than was looked at is named under `truncated`. An empty list would
  mean that there is nothing to do.
- **Its window is about tasks only.** A referral has no date it is due at, and one that nobody has answered is
  exactly what the list is there for.
- **It is sorted here and not in the database,** because it has two sources. That is why it looks at no more
  than 5000 of each.

## Tests

They need the Postgres that the README of [`openrunic-database`](../database/README.md) describes. Each
one has a copy of the demo practice to itself.

```sh
cargo test -p openrunic-api-inbox
```
