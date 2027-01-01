# `openrunic-web-claims`

The billing screens that lead to a claim and back: the fee sheet of a visit, the queue of claims, the
remittances, and the insurance of a patient. How a page is made is in the README of `crates/app-core`.

| Address                    | Module                           |                                                                      |
| -------------------------- | -------------------------------- | -------------------------------------------------------------------- |
| `/billing`                 | `overview`                       | where the money is today, and the way to every other page of billing |
| `/billing/charges`         | `charges`, `fee_sheet`, `picker` | what was done at a visit, up to the claim that is made of it         |
| `/billing/claims`          | `queue`, `claim`, `stage`        | every claim, one step for many of them, and the one that is open     |
| `/billing/remittance`      | `remittances`                    | what payers say they paid, and the payment that is made of it        |
| `/patients/{id}/insurance` | `insurance`                      | who pays first, and whether a policy covers today                    |

`shared` has the look that all pages of billing share, and `crates/web-payments` uses it too. `names` puts the
name to the identifier of a patient or a payer.

## What somebody would otherwise undo

**A total is added up from the rows that are on the page.** It is in whole cents until it is written down, and a
line whose units make no sense counts with what is stored. The amounts above the queue are what is still open. The API says
that about each claim (`openCents`), and the report counts with the same: what was paid, taken off or left to the patient
is not open any more, and a claim to a second payer has open what the first one has left. That is worked out and not
confirmed by the second payer, so the page says it under the amounts when one of them has some of it. Claims that are over
(paid, replaced or void) are in none of these amounts, because nobody waits for those any more.

**An account is overdue while something is still owed there.** A payment can be recorded without bringing the statement up to
date, and the statement keeps its balance and its age then. So the first page counts a patient when something is left
altogether, and as overdue when something of that is over 90 days old. The letters go by the statements, and the list of
those has every one of them.

**What somebody has paid too much on one statement comes off what patients owe,** on the first page as in the report. Old
balances are added up by age, and a newer credit does not make them smaller. In the report it is in the sum of its own age.
The first page has only the oldest ones, so it also says how much of that is left to collect when the same patient has such a
credit in the same currency.

**Every button of the fee sheet saves what was typed first,** also the two that lead to another visit. The sheet is one
form, so somebody who changes the units and then links a diagnosis would otherwise lose the units. The day and the list of
visits stand above it and belong to the same form. The line that is being removed is the exception. A code that was
typed and not added yet stops the button, because "saved" would not be true about it.

**The list has the visits of a day, and below them those before it that nobody has billed.** Nobody knows by themselves
which visit was forgotten, so the list leads there: every visit with a charge that is open and in no claim that stands, the
oldest first. The API answers that with one question. The list goes back a year. For that long a visit opens the chart to
whoever works at the site, and without the chart there is no fee sheet. Whoever may not read claims has the day alone. A
visit that was cancelled or entered in error is in neither part, because nobody is billed for it.

**A visit in a closed chart is left out and counted.** After a year that is nearly every visit, so a day can be without any.
Its page still has the field for the day, and somebody can go on to another one or to what waits.

**A sheet that stood open takes nothing back.** Each line carries what it said when it was drawn, and only a line that
differs from that is saved. If somebody else has changed the same line since then, the page says to what, and nothing is
saved until the button is pressed again.

**Enter in a form with several buttons only shows the page again.** A browser presses the first button of the form,
and that could be the one that removes a charge. `shared::enter` puts a button there that changes nothing.

**A removed charge stays on the sheet,** struck through and without its money, and it can be restored there. It is
the same charge then, with what was paid for it, and a statement that asked for it does so again, unless it went out
again or was corrected without it. Whoever adds the code once more instead has another line. That is another service, which the
patient hears of with the next statement.

**A sheet is locked while a claim of it stands.** The claim has a copy of the charges, and changing them afterwards
would make the two differ. A draft can still be corrected: its page leads here with `correct=true`, and marking the
visit ready again voids the draft before the new claim is made. A claim that was checked can be taken back to a draft
on its page as long as it has not gone out. That leads here as well, and the sheet stays locked until then. Whoever
comes second is refused there. The API accepts a second claim for the same visit, so the claims are read right before
one is made and once more after it. If two people were that quick, the first claim stays and the page voids the other.

**A diagnosis that turned out to be wrong keeps its place and is on no claim.** The charges name a diagnosis by its place in
the list, so leaving one out would link them to its neighbour.

**No insurance blocks billing.** A claim needs somebody to send it to. The first active policy that covers the day of the
visit is taken, in the order on the insurance page.

**A step for many claims says exactly what happened.** Each claim is a request of its own. Some move, some are blocked by an
error, some were moved by somebody else, and for some no answer comes, and then nobody knows. The page never says "submitted"
about a claim that the API did not confirm.

**The queue reads every claim that somebody still waits for, and the latest hundred of each state that is over.** A practice
has thousands of paid ones after a year. The API counts those, and only a search goes through all of them. What waits
stands first, and the longest wait at the top.

**A search finds the names that the list shows.** Somebody can work on the account of a patient whose record belongs to
another site. A search for their name alone would leave them out, so it is asked about the patients of the claims.

**The words of a search are in no address,** because they are most often the name of a patient. That is why they are gone
after a step for many claims: the page that follows has an address.

**Rebilling makes a draft and sends nothing.** The old claim is marked first. The API refuses that the second time, so a claim
is never replaced twice. If the replacement then fails, the old claim says that it has none yet and offers to make it.

**A denied claim and a rejected one can both be billed again, and the payer is told something else about each.** The one
after a denied claim replaces it. A rejected one was turned back before the payer decided, so there is nothing to replace, and
the next one goes out as that one did.

**The patient's part of a line is what is left of it** after the payment and the adjustment, and it is only there once
the payer has decided. Before that the API has zeros, and "0.00" would look like an answer.

**A remittance line is compared with what the claim expects,** as soon as the claim knows it, and with the payer's own
numbers until then. Where the payer allows nothing, or the remittance does not say what it allows, there is nothing to
compare with. If it pays nothing either and leaves nothing to the patient, it has refused the line, and the page says that.

**An exception is a line that somebody has to look at:** nobody has matched it, the payer has refused it, or it paid
something else than expected. `RemittanceLineAnswer::is_exception` says so for the number that is counted when a remittance is
read, and for everything that this page shows. Posting settles none of them. So the billing home counts the lines of the
same remittances that the list behind it has, posted ones as well.

**Posting is asked about,** because it happens once and cannot be taken back on this page. It makes one payment, leaves out the
lines that are not matched to a claim, and changes no claim. The API has no place for how an exception was settled, so the page
offers no buttons for that.

**A remittance that nobody has posted stays in the list,** however many come after it. Of the others the latest hundred are
there.

**The answer about a policy is the practice's own.** It follows from the policy as it was entered. The page says that
no payer was asked, because a patient must not be told that their insurance has said so. No answer is kept, so there is no
history of them.

**A policy that is over stands last and does not move.** Claims go to the others in their order. Moving one gives each of
them the rank of its place, because two can have been entered with the same rank and would then never change places. There
are three ranks, so all from the third place on have the last one. Moving one of them up takes it past all that have the
same.

**Whatever somebody may not see is left out.** A clinician captures charges and is not told that the copay is missing, only
because they may not see payments. Nor does the page tell them that there is a claim. When there is one, the API refuses
what they save, and says who can change the charges.

**No copay on record is not that none is due.** The badge says which of the two it is, because nobody asks for a copay at the
desk when the page says that there is none.
