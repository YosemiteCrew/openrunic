# `openrunic-cds-hooks`

The protocol half of CDS Hooks 2.0: the open contract by which an EMR asks for advice at the moment
a clinician is deciding, and gets back cards to show them.

| Piece              | Entry point                                    |
| ------------------ | ---------------------------------------------- |
| Discovery document | `discovery_document(definitions)`              |
| Service lookup     | `service_by_id(&services, id)`                 |
| Request validation | `CdsRequest::parse(&body)`                     |
| Context accessors  | `require_context` / `context` / `draft_orders` |
| Card construction  | `Card::new(indicator, source, summary)`        |

It holds no clinical logic and no chart access. What the cards actually say is decided in the API,
where the repositories are, so this can be tested without a database.

## The field this deliberately does not honour

A CDS Hooks request may carry `fhirServer`: the address of a server the calling EMR offers, so that a
service can fetch more of the chart. Some services genuinely need it. This one does not, because it
answers about a patient in its own database. So the field is read, recorded on the parsed request,
and never followed, and `fhirAuthorization` is not read at all.

`prefetch` is treated the same way: accepted, noted as offered, and not used. The safety screening
reads the chart this installation holds, not the copy of it that came with the question.

Both are recorded rather than hidden, so the audit trail can say that a caller offered them.

## Why a card is built and not filled in

A card competes for a prescriber's attention against everything else on the screen, and the failure
mode of decision support is not a missing card - it is a stream of them that trains the reader to
dismiss without looking.

The indicator is a promise: `Critical` means stop, and a system that says critical about something
routine has spent the word. The specification asks for a summary of fewer than 140 characters, and a
longer one is cut here, between words where it can be, rather than left to a receiving system to cut
wherever it likes: a summary cut mid-clause by somebody else's renderer can invert its meaning.

The specification requires a card with suggestions to say whether one or several may be taken, and a
receiving EMR that finds it missing has no defined way to render the choice. `Card::suggest` takes
the two together, so a card cannot carry one without the other.
