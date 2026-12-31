# `openrunic-inventory`

What is on the shelf, which lot it comes from, and what leaves it.

| Question                                               | Entry point                                        |
| ------------------------------------------------------ | -------------------------------------------------- |
| Which lots may I draw from, soonest to expire first?   | `shelf.fefo(as_of)`                                |
| Why can I not use this one?                            | `lot.unusable_reason(as_of)`                       |
| How much is on hand, per lot and in total?             | `ledger.balances_by_lot(..)`, `.item_balance(..)`  |
| Which lots do I take this quantity from?               | `shelf.allocate(&ledger, &request)`                |
| How many tablets does this prescription actually need? | `Course { per_dose, doses_per_day, days }.total()` |
| The count disagrees with the book - what do I post?    | `count_variance(counted, expected)`                |
| How much could I actually dispense right now?          | `shelf.usable_balance(&ledger, item_id, as_of)`    |
| What runs out in the next month?                       | `shelf.expiring_within(as_of, days)`               |

Pure and IO-free: no clock, no socket, no database. Every function that cares about time takes the
date to judge against, so a back-dated correction is judged against the date of the event rather
than the date somebody got round to entering it, and a test asserts the same thing every day it
runs.

## What cannot be written down

Most of the ways a stockroom goes quietly wrong are values nobody meant. Here they do not have a
type to be held in.

- **A quantity** is a whole number of millionths of a unit, and never negative. Receive 0.3 mL,
  remove 0.1 and 0.2, and binary floating point leaves -2.78e-17: a loss, a variance against a shelf
  that is right, and a reason to reorder. Six places is what the column holds, so what was checked
  and what was stored are the same number.
- **A status or a movement kind** is one of the ones listed. A misspelled `RECALLED` read from a
  column fails to be read, rather than coming out as available, and a misspelled `RECEIPT` does not
  take stock away as it arrives.
- **A day** is a date. There is no unpadded month to sort in the wrong place.
- **A shelf or a ledger** holds each row once. A join that returns a receipt twice would otherwise
  read as twice the stock. Two rows with one id and different contents are refused, because there is
  no one answer to what either of them was.

## On-hand is derived, never stored

There is no quantity column, and that is the whole design. A column can be set, and once it can be
set it will be, by a well-meant repair of a number that looked wrong - leaving no trace of what was
wrong or who decided it. For a controlled substance that is precisely what an audit exists to
detect, and a system that cannot tell "somebody fixed a typo" from "somebody removed a hundred
tablets and adjusted the count" is not one a practice can defend.

So the ledger is append-only. A mistake is corrected by a compensating movement carrying
`corrects_movement_id` and a reason; both rows stay. The balance moves, the history does not. What
may be posted is a `Postable`, which can only be made from a movement with nothing wrong with it:
an entry that cannot be taken back out has to be checked on the way in.

A movement's direction comes from its kind, so a removal cannot be written as a receipt with a minus
in front of it. It is also why a count variance is two kinds: stock found and stock missing are not
one event with a sign.

## The dose is not the quantity

"One tablet twice daily for ten days" shows three numbers and the quantity that leaves the shelf is
none of them. Deducting the dose hands over a bottle of twenty and records that one tablet left,
which fails nothing, logs nothing, and is found weeks later at a count with no way to tell which of
four hundred dispenses was the bad one.

What a `Request` asks `allocate` for is therefore not a `Quantity`. It is a `Dispensed`, which can
only come from `Course::total` - which does the multiplication - or from
`Dispensed::exactly_this_many_stock_units`, whose name is the point: passing a per-dose figure now
means typing a phrase that says it is not one.

## First expired, not first in

The two orderings agree only when stock arrives in the order it expires, which is exactly what does
not happen. A delivery of short-dated stock arriving after a long-dated one is routine, and FIFO
holds the short-dated box behind it until it expires on the shelf. The waste is invisible in the
code and obvious in the bin.

Lots that cannot expire sort last - there is never a reason to spend something that keeps ahead of
something that does not. Ties break on receipt date and then on id, so the order is total and a
second run of the same numbers reconciles against the first.

Two clocks govern a lot, and the shorter wins: the manufacturer's expiry, and the beyond-use window
that starts when a multi-dose vial is first pierced. The second usually runs out first and is the
one a practice forgets, because it is not printed on anything. Whoever calls this has to know when the
vial was opened. The API has no step that records it yet, so there only the printed expiry counts.

## Divisibility is the caller's call

Thirty tablets may come from two lots. A single 0.5 mL injection may not. The unit does not settle
it - `mL` is divisible when filling a bottle and indivisible within one injection - so a `Request`
has to say, because a wrong guess draws half a dose from each of two vials and no test that only
counts totals would notice.

When enough stock exists but no single lot holds enough, the allocation is
`blocked_by_indivisibility` rather than a plain shortage. That is the state that makes people
distrust a system: the screen says there is no stock, the fridge visibly has some, and both are
true.

## What this crate does not do

Persistence, identifiers and authorisation. `allocate` decides what to take and
`Allocation::movements` builds the rows that record it. Posting them is the caller's, because
deciding and recording are different acts, and a fused version posts the ledger for a dispense that
then fails at the counter.
