# `openrunic-api-claims`

Coverage, charges, claims and remittances: who insures a patient, what a visit costs, asking a payer for
it, and what the payer says it paid.

| Route                                    | What it does                                      | Permission       |
| ---------------------------------------- | ------------------------------------------------- | ---------------- |
| `GET /bff/v0/payers`                     | Who can be billed, by name                        | `coverage.read`  |
| `GET /bff/v0/coverage`                   | The policies, in the order they are billed        | `coverage.read`  |
| `POST /bff/v0/coverage`                  | Records one                                       | `coverage.write` |
| `GET /bff/v0/coverage/{id}`              | Reads one                                         | `coverage.read`  |
| `PATCH /bff/v0/coverage/{id}`            | Corrects one                                      | `coverage.write` |
| `POST /bff/v0/coverage/{id}/eligibility` | Whether it covers a day                           | `coverage.read`  |
| `GET /bff/v0/charges`                    | The fee sheet, and what nobody has billed         | `charge.read`    |
| `POST /bff/v0/charges`                   | Records a charge                                  | `charge.write`   |
| `GET /bff/v0/charges/{id}`               | Reads one                                         | `charge.read`    |
| `PATCH /bff/v0/charges/{id}`             | Corrects one                                      | `charge.write`   |
| `POST /bff/v0/charges/{id}/void`         | Takes it off again, with a reason                 | `charge.write`   |
| `POST /bff/v0/charges/{id}/restore`      | Takes that back                                   | `charge.write`   |
| `GET /bff/v0/claims`                     | The claims, the one that has waited longest first | `claim.read`     |
| `POST /bff/v0/claims`                    | Records a claim with its lines                    | `claim.write`    |
| `GET /bff/v0/claims/{id}`                | Reads one                                         | `claim.read`     |
| `PATCH /bff/v0/claims/{id}`              | Corrects one                                      | `claim.write`    |
| `POST /bff/v0/claims/{id}/scrub`         | Says that somebody has checked it                 | `claim.write`    |
| `POST /bff/v0/claims/{id}/submit`        | Submits a checked claim                           | `claim.write`    |
| `POST /bff/v0/claims/{id}/status`        | Records what became of it                         | `claim.write`    |
| `GET /bff/v0/claims/{id}/lines`          | Its lines                                         | `claim.read`     |
| `GET /bff/v0/claims/{id}/history`        | Every state it was in                             | `claim.read`     |
| `GET /bff/v0/remittances`                | What payers say they paid                         | `payment.read`   |
| `POST /bff/v0/remittances`               | Records one with its lines                        | `payment.write`  |
| `GET /bff/v0/remittances/{id}`           | Reads one                                         | `payment.read`   |
| `PATCH /bff/v0/remittances/{id}`         | Corrects one                                      | `payment.write`  |
| `POST /bff/v0/remittances/{id}/parse`    | Counts the lines that somebody has to look at     | `payment.write`  |
| `POST /bff/v0/remittances/{id}/post`     | Makes a payment of it                             | `payment.write`  |
| `GET /bff/v0/remittances/{id}/lines`     | Its lines                                         | `payment.read`   |

Payments that patients make, statements and collections are in
[`openrunic-api-payments`](../api-payments/README.md).

## Decisions

- **Nothing here talks to a payer.** Whether a day is covered follows from the policy as it was entered, and
  the answer says so (`determination` is `local`). Submitting a claim says that it was sent, and sends
  nothing. A practice that has no clearinghouse works like that, and `crates/adapters` is where one would
  be connected.
- **A policy that was entered by mistake is not answered about.** To say that it does not cover the day would
  mean that somebody had looked at it.
- **A charge that was voided by mistake is restored, and not recorded once more.** Payments, claims and statements name
  the charge. So only the same one has what was paid for it, and another one like it is another service. It is OPEN
  afterwards, also when it was BILLED before: its claims say whether it was billed. One that was billed to the patient
  without a claim is among what nobody has billed then.
- **What comes back on a charge is on its statements at once.** A payment can come in while a charge is voided or costs too
  little, and the balance goes on without that. Whoever restores the charge or corrects its price makes the balance go up
  by as much in the same step. [`openrunic-api-payments`](../api-payments/README.md) has the rule, and says when a
  restored charge waits for the next statement instead.
- **A claim that is a draft here is checked before it is submitted.** So SUBMITTED means that somebody has looked at it.
  Whoever records a claim that began somewhere else says themselves how far it is.
- **There is one way from one state of a claim to the next,** for a button and for a message from a payer. A
  message cannot take a claim to where a person could not have taken it, and each step is added to the
  history. The claim itself only knows the state it is in, and whoever asks why the money has not come has
  to know what happened before.
- **Since when a claim is in its state comes from its history,** and the day of the service from its lines
  (`statusSince`, `serviceDate`). Both are in every answer about a claim, so a list of claims is one question and
  not one for each row. A claim can come to the same state twice, and then the entry that was written last counts.
- **A rejected claim was not decided on.** The payer could not read it. That is why it has no `adjudicatedAt`.
- **What one payer after the other is asked for is open once.** `openCents` is what the payer of a claim has still to pay or
  to decide about, and every page that adds up claims takes that. It goes charge by charge. A charge that no claim before
  asks for is open in full. Of one that claims before ask for as well, a second payer has open what those have left, and
  nothing until they are decided on.
- **The charges say which claim comes before, and not `secondaryOfId`.** That only says that a claim goes to a second payer.
  The one it names can be void by now, be about another visit, or be one of several. Claims to a first payer come first, the
  others follow as they were recorded, and one that replaces another has the place of that one. What is void or was replaced
  has nothing open. Two claims to a first payer do not wait for each other, and both count.
- **A payer decides about a whole claim.** Its amounts are those of the claim, and nobody can say of which charge something is
  left. When several claims come after it, for some of its charges each, what it has left goes to the one that was recorded
  first, up to what can be about these charges, and the rest to the next. So it may stand on another claim than it should,
  and the sum of all is right.
- **How much can be about a charge is kept for each claim.** It is never more than that claim asked for the charge, and what was
  settled for sure is taken off. For three claims about a visit that is exact. With four and more, each about several
  charges, not every way to share the amounts out is tried, and one of them can get more or less than it should. All of
  them together never get more than was left.
- **A claim leaves no more than it was asked for.** A second payer can go by the whole charge, and then what it says that the
  patient has to pay has in it what the first one has settled. A third payer is asked for what the second one was asked for,
  without what that has paid and what is still open there. So what one payer after the other has paid and what is open on
  their claims never comes to more than the charge.
- **A claim takes no more of what is left than it asks for.** Its total can be less than its lines come to, and the rest is
  there for the next one, also when that is about the same charge. What a claim does ask for and nobody was asked for
  before comes first.
- **The amounts of a second payer are its own** as long as they come to no more than it was asked for. When they come to
  more, they have in them once more what the payers before have settled.
- **What is open on a claim to a second payer is worked out** from what the ones before have left. Its own payer has not said
  so, and a page that adds up claims says that beside the sum. It goes by `openIsWorkedOut`, which comes from the same
  calculation as the amount. A corrected claim has it as well, although only the one it replaces names the first payer's.
- **Whoever records a claim and may not open the account is not told what is open on it.** That would say what another payer
  has left. The answer has no `openCents` then.
- **A denial belongs to the time of the decision.** With `window=adjudicatedAt` a period is about when the payer decided,
  and the claim itself can be months older. For one that was decided on before it was recorded here nobody has said when that
  was, so the moment of recording counts.
- **Whoever may not read claims leaves the charges of a billed visit alone.** The claim has a copy of them. Nobody tells a
  clinician that there is one, so what they add would be asked of the patient, and what they take off would still be asked
  of the payer. While a claim for the visit stands, that is a 409 that says whom to ask. Whoever bills can still do both.
- **What nobody has billed is one question.** `unbilledOnly=true` lists the charges that are open and in no claim that
  stands. A claim that was voided or replaced does not stand. The charges of a visit that was cancelled or entered in
  error stay open, and are not among them: nobody owes anything for such a visit. It takes `claim.read` as well, because
  the answer says something about claims. The whole practice works on this list, so one closed account does not keep it
  back: what is in such accounts is left out, and `leftOut` says how much that is. A list that names a patient or a visit is
  refused as a whole all the same, because a number would be about one patient there.
- **A remittance is posted once.** It is held while that happens. Of two people who post it at the same time
  one makes the payment, and the other is told that it is posted. The payment, its parts and the new state
  are written together or not at all.
- **A line without what the payer allows gets what is left to the patient when nothing was paid.** A remittance on paper
  often does not say it. As nothing, a service that the patient has to pay altogether would look like one that the payer has
  refused. A line on which something was paid stays without it, and with that without a verdict: what was paid and what is
  left to the patient would always add up to what they are compared with.
- **A line that pays nobody is left out and counted.** Nobody has found its claim, or the payer paid nothing
  for it. It is no reason to keep the rest of the money waiting.
- **What is somebody's work is said by one function,** `RemittanceLineAnswer::is_exception`: a line that nobody has
  matched to a claim, that the payer refused, or for which it paid something else than expected. Parsing counts them, and
  the page lists them. Such a line can have its claim, and is posted then like any other. What the payer allows and leaves
  to the patient altogether is no exception, because nobody has to ask the payer about it.
- **A remittance is worked on by somebody who can open every account in it.** Counting its lines and posting it move the
  balance of everybody whom it names. Whoever only looks at the lines gets those they can open with
  `leaveOutClosed=true`, and `leftOut` says how many more there are.
- **A payer can take back what it has paid.** The line for it has every amount below nothing. When a remittance takes
  back more than it pays, nothing arrives: it is recorded with a total of 0.
- **A payment is never smaller than what is handed out of it.** It is as much as the remittance says, or as its
  lines say when that is more. It is more when the payer takes something back on a line that nobody has matched.
- **Recording and posting a remittance may take five minutes,** where every other route here has half a minute. Every
  line is written by itself, and what is not done in time is not there at all, however often somebody tries.
- **Posting a remittance leaves the claims as they are.** What a payer decided about a claim is recorded with the
  claim, by a person or by the message that says it.
- **A remittance is in nobody's chart, and its lines are.** They say what was done for whom and what they still
  owe. So reading, parsing and posting them takes a relationship with everybody whose claims they name, and
  one patient who is out of reach keeps all of the lines back.
- **A line of a remittance says what the claim expects,** next to what was paid (`expectedCents`), and whose claim it
  is. It is what the line of the claim says that the payer pays, and nothing at all while the payer has not decided or
  when two lines of the claim could be meant. Whoever posts sees at once where the two differ. The front desk may read
  what was paid, and no claim, so for it these fields are empty.
- **Whoever bills can enter something for a patient they have nothing to do with yet.** The patient has to
  belong to the practice, and that is all. Reading or changing it afterwards takes more.
- **A payer is only a name here.** Everybody at the practice who may read a policy may read whom it is with, and in
  the portal the list is empty. It leaves out the address and the numbers of the payer that nobody is shown, and
  there is no route that changes one.
- **Amounts are whole cents,** and what does not fit into the column is refused before anything is written.

## Tests

They need the Postgres that the README of [`openrunic-database`](../database/README.md) describes. Each
one has a copy of the demo practice to itself.

```sh
cargo test -p openrunic-api-claims
```
