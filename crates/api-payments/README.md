# `openrunic-api-payments`

Payments, statements, and which unpaid balances have to be chased today.

How a group of routes is written, checked and tested is in the README of
[`openrunic-api-core`](../api-core/README.md). This one only says what is particular here.

| Route                                    | What it does                                  | Permission      |
| ---------------------------------------- | --------------------------------------------- | --------------- |
| `GET /bff/v0/payments`                   | What came in, from patients and from payers   | `payment.read`  |
| `POST /bff/v0/payments`                  | Records a payment and what it is applied to   | `payment.write` |
| `GET /bff/v0/payments/{id}`              | Reads one                                     | `payment.read`  |
| `PATCH /bff/v0/payments/{id}`            | Corrects one, but not its amount or its state | `payment.write` |
| `GET /bff/v0/payments/{id}/allocations`  | What it was applied to                        | `payment.read`  |
| `POST /bff/v0/payments/{id}/post`        | Posts it                                      | `payment.write` |
| `POST /bff/v0/payments/{id}/void`        | Voids it                                      | `payment.write` |
| `POST /bff/v0/payments/{id}/refund`      | Gives it back                                 | `payment.write` |
| `GET /bff/v0/statements`                 | What patients were told they owe              | `payment.read`  |
| `POST /bff/v0/statements`                | Records a statement                           | `payment.write` |
| `GET /bff/v0/statements/{id}`            | Reads one                                     | `payment.read`  |
| `PATCH /bff/v0/statements/{id}`          | Corrects one                                  | `payment.write` |
| `GET /bff/v0/statements/{id}/lines`      | What it is made of, visit by visit            | `payment.read`  |
| `POST /bff/v0/statements/{id}/generate`  | Makes a bill of a draft                       | `payment.write` |
| `POST /bff/v0/statements/{id}/send`      | Says that it was sent, and how                | `payment.write` |
| `POST /bff/v0/statements/{id}/notice`    | Says that the next reminder was sent          | `payment.write` |
| `POST /bff/v0/statements/{id}/hold`      | Agrees not to chase it for a while            | `payment.write` |
| `POST /bff/v0/statements/{id}/write-off` | Gives the debt up                             | `payment.write` |
| `GET /bff/v0/collections/worklist`       | What has to be done today about what is owed  | `payment.read`  |

An app uses the types and the addresses, and nothing else:

```rust
let sought = StatementQuery { status: Some(StatementStatus::Sent), ..StatementQuery::default() };
let address = with_query(path::STATEMENTS, &sought)?;
let found: Page<StatementAnswer> = /* what the server answers to GET address */;
```

## Decisions

- **Money is a whole number of cents,** and is added up in numbers wide enough that no sum of them can
  turn into another one.
- **The amount of a payment never changes, and neither does an allocation.** What a patient owes is what
  was charged minus what was allocated, so taking something back means adding its opposite.
- **A payment is refunded or voided once, and as a whole.** Every allocation gets a counterpart, also the
  ones that are adjustments, and together they come to nothing. The payment is locked while that happens.
  Whoever is second waits, and is then told that it is done. So nobody can give back more than there is.
- **Whoever takes back a payment has to look after everybody it was applied to,** and so has whoever
  wants to see what that was. One payment of an insurer is for many patients and in nobody's chart
  itself.
- **A payment that is in nobody's chart is there for the whole practice.** Whoever may read payments may
  read it, whichever site they work at.
- **Who posted a payment is who was signed in,** also for one that is recorded as posted. A program
  cannot post one, because nobody would have done it. It can record one that was posted already, and that
  one names nobody.
- **The link that opens a bill is in no answer.** An answer says whether there is one and until when it
  works.
- **Which reminder goes out next follows from the statement and from the policy of the practice.**
  Whoever sends it cannot say which one it is, and is refused when it is not due. That keeps a job that
  runs twice from chasing a patient twice.
- **A reminder does not make a debt younger.** Its age counts from the day the patient had the first
  letter, and `deliveredAt` stays that day.
- **`isOwed=true` finds the statements on which something is left to pay.** That takes both the state and the amount. One
  that was settled through its account keeps its state and has no amount, and one that is paid, void or written off keeps
  its amount.
- **The lines of a statement are worked out when they are read.** What an insurer has decided about says
  how much of it is for the patient, and what is on no claim is for the patient as a whole. A claim that
  waits for its insurer asks the patient for nothing, and so does one that is to be billed once more. It
  stops counting when it is void or another one has taken its place. A payment counts as long as it is
  posted, and only in the currency of the statement: five euros are not five dollars. The balance on the
  statement stays what the patient was told, until a payment settles it or somebody corrects it.
- **A payment brings the balance of its statements up to date.** Whoever records, posts, voids or refunds
  one with `settles` gets both in one step or neither. The balance then says what the patient owes for the
  visits of the statement, without what is still open of anything that came in after it, because nobody told
  them about that. So whoever pays for what the letter asked for has paid the letter, whatever else is open
  by then, and nobody is asked again for what was cancelled and paid back. Visits at every site count, also
  at one that is closed to whoever takes the payment: the patient owes the same whoever is at the desk, and
  nobody is shown those visits. A payment is about the statements that asked for a visit it is for, whatever
  has become of that visit. A draft among them moves too, and one that was given up stays as it is. One in
  another currency is refused when the payment is taken. When it is given back that statement is left alone,
  because it never counted the payment.
- **A statement keeps what it asked for,** for every claim and every charge, and which payments had come by
  then. The balance follows from that and from what is owed now, so it is the same in whatever order things
  happen. What else was in the balance stays there, such as an older debt, or a part that the patient was let off.
- **Whoever says the balance that a statement has already says nothing new about what it is for,** and neither
  does a reminder, as long as what it asked for still comes to that balance. When it does not and what is there now
  does, the statement asks for that. So a wrong code can be corrected before a draft goes out.
- **A service that is entered again takes the place of the one that was voided.** It is the same service on the
  same visit, by its code, and it came in after the patient was told. The fee sheet restores what was removed in
  that way. However often it is entered, all of it together counts up to what they were told about whatever was voided
  of it, like a price that is corrected in place. A charge does not say which other one it replaces, so nothing else
  counts as that: any other service that comes in late is new to the patient and waits for the next statement,
  whatever was voided. So a wrong code is best corrected in place, with `PATCH`.
- **What was on one claim stays together** when the claim is voided, also when it goes out on several, if the
  patient was told about the claim. Nobody can tell which part of that was for which charge. What they paid for any
  other claim pays first for those services on it that the statement asks for, and then for the rest of them. In the same
  way a payment for a late service that was entered again as several is for all of these.
- **The open parts of a line are in the order in which they are paid.** First comes what the statement asks for,
  and then what has come in since. Something that costs more by now can be there twice. `askedForCents` says how much
  of a line the statement asks for. A payment for several visits pays that on each of them before anything else. So
  whoever pays what the letter says has settled it, and every program that takes a payment can divide it in the same
  way. A part that the patient was let off is not taken off any line, because nobody knows which visit it was for.
- **A statement from before 0.6.0 does not say what it asked for,** and neither does one that was recorded by
  somebody who may not open the account of the patient. The first payment that settles it works that out, or the next
  reminder, from what had been entered and paid by the time its balance was said, and keeps it. Nobody can tell any more
  what was voided before that, or got another price, or was moved to another day. So that stays in the balance until
  somebody corrects it or writes the statement off, and the page says that the two differ.
- **The caller can name a payment.** Under an `id` that is taken nothing is recorded, so a request that is sent
  twice pays once.
- **Nobody is asked twice for the same money.** What a patient paid for a claim or a charge that is gone
  by now has paid for the rest of that visit, and too much for one charge is there for the others. An
  insurer gets back what it paid for a claim that is void, so that counts for nothing.
- **Nobody gets back more for something than they have paid for it.** What is more than that had been paid for
  something else, so it is owed again for the first thing that the statement asked for.
- **What the practice has given up stays off the balance** when the charge or the claim is voided, although the lines
  ask for it again. When it is given up once more for what is in the place of that one, only the larger amount counts.
- **The lines leave out visits at a site that the reader has no grant for,** like every list. So they can
  come to less than the balance. A visit of which every charge was voided is not there either, nor is one
  that was cancelled or entered in error, and what was paid for it has to be given back.
- **On hold is no state.** It would hide the bill from every report that asks for what was sent, although
  the money is still owed.
- **Written off is not void.** Void says that the statement should never have been sent. The difference
  is the one between a debt that was given up and a mistake in the billing.
- **The worklist has no pages and is worked out when it is read.** It is refused as a whole when one
  account on it is closed to the reader, because a list with a gap looks like a complete one. A visit at one
  of their sites opens the account of a patient for good, so an old debt does not close it. With
  `leaveOutClosed=true` it goes on without the closed ones, and `leftOut` says on how many of them something is owed,
  whatever is to be done about them. The parts of a payment can be read in the same way, because a payer pays for patients of every site
  at once.

## Tests

They need the Postgres that the README of [`openrunic-database`](../database/README.md) describes. Each
one has a copy of the demo practice to itself.

```sh
cargo test -p openrunic-api-payments
```
