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
  statement stays what the patient was told, until somebody corrects it.
- **A payment can move the balance of its statements as well.** Whoever records, voids or refunds one with
  `settles` gets both in one step or neither. The balance moves by as much as the visits have moved. It is
  not set to what they come to, because a balance from another program has no visits. A payment remembers
  whether it lowered the balances. Taking back one that did not, as from before 0.6.0, raises only those of
  statements that were made after it, because these count it already. Visits at every site
  count, also at one that is closed to whoever takes the payment: the patient owes the same whoever is at the
  desk, and nobody is shown those visits. A statement that was given up stays as it is. One in another
  currency than the payment is refused when the payment is taken. When it is given back that statement is left
  alone, because it never counted the payment.
- **Nobody is asked again for a visit that they got their money back for.** The balance of a statement goes on
  asking for a visit that was cancelled, entered in error or voided after the statement was made. What is paid
  for that visit lowers it, because the patient still has the letter. Giving it back does not raise it, because
  nobody owes the money. What is left of the visit stays in the balance until the practice voids the statement
  or writes it off, and the page says that the two differ.
- **The caller can name a payment.** Under an `id` that is taken nothing is recorded, so a request that is sent
  twice pays once.
- **Nobody is asked twice for the same money.** What a patient paid for a claim or a charge that is gone
  by now has paid for the rest of that visit, and too much for one charge is there for the others. An
  insurer gets back what it paid for a claim that is void, so that counts for nothing.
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
