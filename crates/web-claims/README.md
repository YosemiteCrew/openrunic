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
line whose units make no sense counts with what is stored. The amounts above the queue are what is still open, which is what
was billed less what was paid. Claims that are over (paid, replaced or void) are in none of them, because nobody waits for
those any more.

**Every button of the fee sheet saves what was typed first.** The sheet is one form, so somebody who changes the
units and then links a diagnosis would otherwise lose the units. The line that is being removed is the exception. A code
that was typed and not added yet stops the button, because "saved" would not be true about it.

**A sheet that stood open takes nothing back.** Each line carries what it said when it was drawn, and only a line that
differs from that is saved. If somebody else has changed the same line since then, the page says to what, and nothing is
saved until the button is pressed again.

**Enter in a form with several buttons only shows the page again.** A browser presses the first button of the form,
and that could be the one that removes a charge. `shared::enter` puts a button there that changes nothing.

**A removed charge stays on the sheet.** The API voids it and has no way back, so restoring records the same charge
once more. The sheet then shows only the new one, because two rows would say that the service was given twice.

**A sheet is locked while a claim of it stands.** The claim has a copy of the charges, and changing them afterwards
would make the two differ. A draft can still be corrected: its page leads here with `correct=true`, and marking the visit
ready again voids the draft before the new claim is made. Whoever comes second is refused there. The API accepts a second
claim for the same visit, so the claims are read right before one is made and once more after it. If two people were
that quick, the first claim stays and the page voids the other.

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

**The words of a search are in no address,** because they are most often the name of a patient. That is why they are gone
after a step for many claims: the page that follows has an address.

**Rebilling makes a draft and sends nothing.** The old claim is marked first. The API refuses that the second time, so a claim
is never replaced twice. If the replacement then fails, the old claim says that it has none yet and offers to make it.

**The patient's part of a line is what is left of it** after the payment and the adjustment, and it is only there once
the payer has decided. Before that the API has zeros, and "0.00" would look like an answer.

**A remittance line is compared with what the claim expects,** as soon as the claim knows it, and with the payer's own
numbers until then. Where the payer allows nothing there is nothing to compare with. Such a line shows the payer's code
and no verdict.

**Posting is asked about,** because it happens once and cannot be taken back on this page. It makes one payment, leaves out what
did not match, and changes no claim. The API has no place for how an exception was settled, so the page offers no buttons
for that.

**A remittance that nobody has posted stays in the list,** however many come after it. Of the others the latest hundred are
there.

**The answer about a policy is the practice's own.** It follows from the policy as it was entered. The page says that
no payer was asked, because a patient must not be told that their insurance has said so. No answer is kept, so there is no
history of them.

**A policy that is over stands last and does not move.** Claims go to the others in their order. Moving one gives each of
them the rank of its place, because two can have been entered with the same rank and would then never change places.

**Whatever somebody may not see is left out.** A clinician captures charges and is not told that the copay is missing, only
because they may not see payments.
