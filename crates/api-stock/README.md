# `openrunic-api-stock`

The stockroom: what a practice keeps, which carton of it is on which shelf, what came in, what left and for
whom, and what a count found.

How a group of routes is written, checked and tested is in the README of
[`openrunic-api-core`](../api-core/README.md), and how stock is counted in that of
[`openrunic-inventory`](../inventory/README.md). This one only says what is particular here.

| Route                                | What it does                                             | Permission         |
| ------------------------------------ | -------------------------------------------------------- | ------------------ |
| `GET /bff/v0/inventory/items`        | The catalogue                                            | `inventory.read`   |
| `POST /bff/v0/inventory/items`       | Adds something to it                                     | `inventory.write`  |
| `GET /bff/v0/inventory/items/{id}`   | Reads one item                                           | `inventory.read`   |
| `PATCH /bff/v0/inventory/items/{id}` | Changes one                                              | `inventory.write`  |
| `GET …/inventory/items/{id}/stock`   | What a site has of one item, carton by carton            | `inventory.read`   |
| `GET /bff/v0/inventory/lots`         | The cartons at a site                                    | `inventory.read`   |
| `GET /bff/v0/inventory/expiring`     | What goes off soon                                       | `inventory.read`   |
| `GET /bff/v0/inventory/reorder`      | What has to be ordered                                   | `inventory.read`   |
| `POST /bff/v0/inventory/receipts`    | Books in a delivery                                      | `inventory.write`  |
| `POST /bff/v0/inventory/dispenses`   | Hands something to a patient                             | `inventory.write`  |
| `POST …/inventory/administrations`   | Gives a dose here                                        | `inventory.write`  |
| `POST /bff/v0/inventory/wastages`    | Throws something away                                    | `inventory.write`  |
| `POST /bff/v0/inventory/counts`      | Holds a count of the shelf against the ledger            | `inventory.adjust` |
| `POST …/inventory/status-changes`    | Recalls, sets aside or retires cartons, or releases them | `inventory.write`  |

To release a carton takes `inventory.adjust` as well.

## Decisions

- **How much there is of something is stored nowhere.** It is added up from every movement whenever somebody
  asks. So nobody can set it, and nothing may ever limit how many movements are read: the balance of a part of
  the ledger is a wrong number that looks like any other.
- **Nothing is changed or taken back.** A mistake is put right by another entry, and both stay. No role of the
  application may change or delete a line of the ledger or of a history.
- **Whoever writes about a carton holds it first, and reads its ledger only then.** Two people who both see the
  last tablet would otherwise both be given it. All cartons of one request are held before anything else is
  done, in the order of their identifiers. Taken in the order in which they are named, two requests could wait
  for each other for ever. A carton that is new cannot be held, because it is not there yet, so a delivery
  holds the items first. When two bring the same new carton at once, the second finds the one that the first
  has added.
- **What leaves the shelf, the lines that say so and the fill of the prescription are kept together or not at
  all.** So are a recall in the row of the carton and in its history. The list of recalled cartons goes by the
  row and every report by the history, so a carton with only one of them is recalled in one place and good in
  the other.
- **A carton has the state it had on the day that is asked about.** Whoever reconciles the first of the month
  must not be told that a carton was recalled when that was on the tenth. That is why a new carton begins its
  history with an entry, why no change is dated before another or in the future, and why a state and a day
  cannot be asked for at once.
- **Today is the day where the shelf is,** and not where the server is.
- **What goes off first leaves first,** not what came first. Of two that go off on the same day it is the one
  that came first. The rule is in `openrunic-inventory`.
- **Part of what was asked for is never handed out.** At a counter somebody is there to be told that ten more
  are owed. A program would have no reason to look. The answer has both numbers, and one that says that there is
  enough but not in one carton says exactly that.
- **How much is said in one of two ways:** a delivery in packs or in units, a course or a quantity. Whoever
  sends both does not know which of them they mean. Packs are counted out once, where the delivery is booked in,
  and a course is multiplied out once, where it leaves.
- **Whether something may come out of two cartons has to be said each time.** It does not follow from the unit:
  millilitres may when a bottle is filled, and may not within one injection.
- **Who hands things out does not count them.** Otherwise the person who took something could explain away that
  it is missing. For the same reason a clinician may set a carton aside and may not release it. Setting aside
  keeps back what nobody has shown to be bad, and only a release can reach a patient.
- **Wasting names the carton.** Everything else chooses one. Whoever throws away the rest of a vial has it in
  their hand, and a carton that was chosen here would be a sealed one.
- **A controlled substance is destroyed before two people.** The witness has to be somebody with an active account in
  the practice, and not the person who posts it.
- **That a carton was opened cannot be recorded yet.** So how long it may be used after that is kept and ends nothing.
- **A count that agrees is kept, too.** To show that the shelf was right is most of what it is for. One that
  does not has both figures in its reason, because the line in the ledger only says by how much.
- **The unit and the code of an item stay what they are.** The unit says what every quantity in the ledger
  means.
- **Handing something out takes no reason to open the chart.** Somebody can stand at the counter for the first
  time. Whoever names a visit, a prescription or an immunisation has to have one, because those are read.
- **Neither what a prescription says nor whether it is signed is looked at here.** The fill is recorded either
  way, and the refills are counted in `openrunic-api-medications`.

## Tests

They need the Postgres that the README of [`openrunic-database`](../database/README.md) describes. Each
one has a copy of the demo practice to itself.

```sh
cargo test -p openrunic-api-stock
```
