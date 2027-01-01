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
| `GET /bff/v0/patients/{id}/balance`      | What a patient owes altogether                | `payment.read`  |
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
  waits for its insurer asks the patient for nothing but what the statement asks for of it, such as the
  copay, and so does one that is to be billed once more. That can be paid before the decision. A claim
  stops counting when it is void or another one has taken its place. A payment counts as long as it is
  posted, and only in the currency of the statement: five euros are not five dollars. The balance on the
  statement stays what the patient was told until a payment settles it, somebody corrects it, or a charge
  comes back that a payment had left out of it.
- **A payment brings the balance of its statements up to date.** Whoever records, posts, voids or refunds
  one with `settles` gets both in one step or neither. The balance then says what the patient owes for the
  visits of the statement, without what is still open of anything that came in after it, because nobody told
  them about that. So whoever pays for what the letter asked for has paid the letter, whatever else is open
  by then, and nobody is asked again for what was cancelled and paid back. What the letter asked for and what
  waits for an insurer by now stays in the balance until that has decided. What was paid ahead for a claim is
  there for that claim until then, and is off nothing else that a letter asks for. Visits at every site count, also
  at one that is closed to whoever takes the payment: the patient owes the same whoever is at the desk, and
  nobody is shown those visits. A payment is about the statements that asked for a visit it is for, whatever
  has become of that visit. A draft among them moves too, and one that was given up stays as it is. One in
  another currency is refused when the payment is taken. When it is given back that statement is left alone,
  because it never counted the payment.
- **A payment can say what was open when its amount was agreed on.** Two people can take the same money at the same
  moment, when neither has seen the payment of the other one yet. So `stillOpen` names the statements and gives the
  `open` of their lines back as it was read. That is compared while nobody else can take a payment for them. When
  something else is open by now, also when it comes to as much, or when one of them was given up, the answer is a 409
  and nothing is recorded. Without it nothing is compared, because more than is open can be meant that way, such as
  what somebody pays ahead.
- **What comes back is asked for at once.** When a charge is voided or costs less and a payment comes in, the balance goes
  on without that. Whoever then restores the charge or corrects its price makes the balance go up by as much in the
  same step (`LeftBefore`), as far as the patient was told about it. Otherwise nobody might ask for it any more: nobody
  is reminded of a statement on which nothing is left to pay, and the page for payments does not show it. The balance
  goes up by what comes back and by nothing else, as far as it does not say that already, and it never becomes less
  this way. What costs less waits for the next payment, and so does what an insurer decides anew.
- **A statement keeps what it asked for,** for every claim and every charge, and which payments had come by
  then. The balance follows from that and from what is owed now, so it is the same in whatever order things
  happen.
- **A balance can say more than the visits in its period come to.** When that is just what was still open from
  before the first day, the statement is about those visits as well. When it is the copay of a claim that waits for
  its insurer, as the patient's coverage has it, that is a part of what the claim leaves to them in the end. What
  they had paid too much for another visit can be off that as well. What anything else is for is not known here,
  such as a debt from another program. That stays in the balance until somebody corrects it.
- **A balance can say less.** Then the patient was let off the rest. What comes off the visits after that, such as
  with the decision of an insurer, was a part of it, as far as it goes.
- **Whoever says the balance that a statement has already says nothing new about what it is for,** and neither
  does a reminder: it goes on asking for what is still there of that. Only when this does not come to the balance,
  and what is there now explains the balance as well as the old did, it asks for what is there now. So a wrong code
  can be corrected before a draft goes out. Either way what was voided or cost nothing by then is no part of it any
  more, as far as the balance can be explained without it, and what was paid for that has paid for the rest of the
  visit. When it is restored or costs something again after that, it waits for the next statement. But when the
  balance still has everything in it that has come off since, because no payment has brought it up to date, the
  patient is told about all of that once more. So it is asked for again when the mistake is corrected.
- **A charge is the service that the patient was told about, and no other one takes its place.** One that was voided by
  mistake and is restored is on the statement as before, and what was paid for it is for it again. One whose code or
  price was wrong is corrected in place, with `PATCH`, and counts up to what they were told. Every other charge is
  another service, also with the same code on the same visit: only those who were there know whether it was given
  twice. So it is new to the patient and waits for the next statement, whatever was voided. Whoever has removed a
  charge by mistake restores it (`POST /bff/v0/charges/{id}/restore`), as the fee sheet does, and does not record it
  once more.
- **What was on one claim stays together** when the claim is voided or another takes its place, also when it goes out
  on several, if the patient was told about the claim. Nobody can tell which part of that was for which charge. What
  they paid for any other claim pays first what the statement asks for of each service on it, then what the same
  costs more by now, and then what is new to them.
- **The open parts of a line are in the order in which they are paid.** First comes what the statement asks for,
  and then what has come in since. Something that costs more by now can be there twice. `askedForCents` says how much
  of a line the statement asks for. A payment for several visits pays that on each of them before anything else. So
  whoever pays what the letter says has settled it, and every program that takes a payment can divide it in the same
  way. All lines together never ask for more than the balance. It is less than what is open when the patient was let off
  a part, or has something to come back for one of the visits. Nobody knows which of the others that is for, so the
  oldest visits ask first, and that part is paid last.
- **A statement from before 0.6.0 does not say what it asked for,** and neither does one that was recorded by
  somebody who may not open the account of the patient. That is worked out from what had been entered and paid by the
  time its balance was said. A charge that was voided since was on it, and so was a visit that was cancelled since.
  The audit trail says which these are, because when a row was changed last says nothing about what was changed. What
  another program has voided in the database by itself is not in the trail, so that stays in the balance as well. The
  next reminder keeps what it finds, and so does a payment with `settles` for one of its visits. One for anything else
  does only when that explains the balance: otherwise something can be wrong for the moment, and come back. Nobody can
  tell any more what got another price since or was moved to another day. So that stays in the balance until somebody
  corrects it or writes the statement off, and the page says that the two differ.
- **The caller can name a payment.** Under an `id` that is taken nothing is recorded, so a request that is sent
  twice pays once.
- **Nobody is asked twice for the same money.** What a patient paid for a claim or a charge that is gone
  by now has paid for the rest of that visit, and too much for one charge is there for the others. An
  insurer gets back what it paid for a claim that is void, so that counts for nothing.
- **Nobody gets back more for something that has come in since than they have paid for it.** What is more than that had
  been paid for something else, so it is owed again for the first thing that the statement asked for.
- **What the practice has given up on a claim stays off the balance** when the claim is voided, although the lines ask
  for it again. It is divided over what was on that claim, first over what is still to be paid, and takes no more off
  any of it than the patient was told. When more is given up than that, it is no credit once the claim is void: what
  they have paid is for what the lines ask for again.
  When it is given up once more for one of these, that is once. What was given up on a claim that was void before the
  statement never comes off it, because the balance goes on without that.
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
- **Several balances on the worklist come to what `addsCents` says.** Two statements can ask for the same visit, and the
  patient pays for it once. When two balances of one patient do, each of their balances on the list says what it adds to
  those further up. What a balance asks for besides its visits is in no other. What was paid too much for a visit is there
  once as well.
- **`addsCents` goes by how things are now,** like the lines. So it leaves out what was paid since without `settles`, and what
  has come off. It never comes to more than a balance says, such as after a payment that was given back without `settles`,
  because nobody has told the patient about that. A patient whose statements share no visit has no `addsCents`. Their
  balances count as they stand, also when no payment has brought them up to date.
- **`addsCents` belongs to the list and not to the statement.** With another `action`, or without the closed accounts, other
  balances are on the list, and it is worked out for those. It counts the visits at every site, like the balance. Nobody
  reads there which claims, charges and payments it comes from, and the audit trail does not say that they were shown.
- **What a patient owes altogether is worked out in the same way,** for every statement that has gone out to them and also when
  there is only one. So `GET /bff/v0/patients/{id}/balance` can be less than the statements say, and never more. A statement
  that was paid keeps what it came to and does not count, and one below zero is money that they are to get back. The staff read
  it beside the chart, and the patient reads the same amount in the portal. The worklist is about everybody at once, and
  nobody waits there until every account was read.

## Tests

They need the Postgres that the README of [`openrunic-database`](../database/README.md) describes. Each
one has a copy of the demo practice to itself.

```sh
cargo test -p openrunic-api-payments
```
