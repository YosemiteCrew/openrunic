# `openrunic-adapters`

Where openrunic meets other people's systems: what each kind of partner can be asked, a partner in
memory for every kind, and a record of every call.

| Seam            | What goes across                                                        |
| --------------- | ----------------------------------------------------------------------- |
| `Erx`           | A finished prescription out, and what the network says of its delivery  |
| `Clearinghouse` | X12 documents out and back, sealed. `crates/x12` writes and reads them  |
| `Labs`          | An order out, and results back as observations                          |
| `Payments`      | Authorise, charge, refund, keep a card by reference, set up a plan      |
| `Fax`           | A reference to a document out, and whatever has arrived                 |
| `Sms`           | A message out, and replies and opt-outs back                            |
| `Video`         | A room for one visit, and a token for each person who may enter it      |
| `AddressVerify` | An address out, and a verdict back with the way the post would write it |

The application knows the seam and never the vendor. A practice that changes its clearinghouse
changes its installation, and the code that sends claims stays as it is. No vendor is named here,
and nothing that uses this crate names one either.

## Asking a partner

`Partners` has a field for each seam, and it is empty until somebody chooses an adapter for it.
Nothing stands in for a partner that is missing. `partner.perform(claim).await` gives the receipt or
a failure, and the documentation of `Partner` shows what a caller makes of either. It needs a Tokio
runtime that keeps time, because nobody waits longer than `timeoutMs` of the configuration.

After a timeout nobody here knows whether the partner has done the work. It is the same when whoever
was waiting has gone away, and the record calls that one `unfinished`. What has an idempotency key can
be asked for again, and so can what changes nothing. About a claim, an order or a prescription
somebody has to find out first, or the partner has two of it.

A failure is a value from a closed list, and the sentence that it prints is made of codes, so it can
be logged as it is. A card that is declined is not a failure. The call did what it should, and
whoever is at the desk needs the code to know what to ask for next.

## Writing an adapter for a vendor

It goes into a crate of its own, outside this repository. The first page of the documentation has a
whole one (`cargo doc -p openrunic-adapters --open`). In short:

1. Implement `Adapter`, and `Performs` for every operation of the seam. One that is missing does not
   compile, and neither does an adapter for a contract that has changed since.
2. Start with `secrets`. It checks the configuration and looks up what it refers to, so an
   installation that lacks a secret fails when it starts, with somebody watching.
3. Read what the vendor sent with the operation's own `read`. That gives the right failure for an
   answer that is not as promised, with the names of the fields and nothing of what was in them.
4. List what the vendor offers in `Descriptor::features`. The application asks for a feature and
   never for a vendor.
5. Return a failure and do not panic. Store nothing, and log nothing that was sent or received. Why
   a partner refuses is a code in lower case and never its own sentence, because failures are logged.
   What is no code arrives as `not_a_code`.
6. Say `Unavailable` only when the partner has certainly not got the request, because whoever hears
   it sends it again. When the connection breaks on the way nobody knows, and that is a `Timeout`.

What every adapter would have to remember is not left to it. A `Partner` is around each one, and
there it is seen to, for every vendor, that the feature is there, that the question and the answer
are within the contract, that the time is kept, that a failure is told in codes, and that the call is
recorded.

## Partners in memory

`mock` has an adapter for every seam that needs nobody at the other end. A development installation
runs on them.

**They repeat themselves.** The same seed and the same calls give the same answers to the last byte.
Their clock starts at the beginning of 2026 and goes on by a second whenever they look at it.

**They remember.** A claim that was sent is in the next batch of acknowledgements and then in the
next remittance. A prescription goes from queued to transmitted to filled, a step whenever somebody
asks, and cannot be taken back after that. A payment is charged once and refunded up to its amount.

**They do nothing twice for the same key.** Whoever brings an idempotency key again gets the first
answer again. A key that comes back with something else is refused with `idempotency_key_reused`.
What has no key, such as a claim or a prescription, is done every time.

**They fail when they are told to**, which is why they exist. A partner's own test system does not
time out on request or take half of a batch on the third call, and that is when a practice loses a
result or charges a card twice.

| `Fault`             | What the caller gets | What it means                                       |
| ------------------- | -------------------- | --------------------------------------------------- |
| `Timeout`           | `Timeout`, retryable | No answer, at once. Nothing has happened here       |
| `Rejection`         | `Rejected`           | A refusal with a code. Nothing has happened either  |
| `PartialSuccess`    | `Partial`            | The first of several is taken. A single one is not  |
| `MalformedResponse` | `MalformedResponse`  | The work is done, and the answer is not as promised |

An `Injection` says which of these happens, at which operation and on which call. The first that
fits is the one that happens. A partner can also be `HealthState::Unavailable`, and then it takes no
work at all, or have fewer `features` than the seam, and then it does not do what needs the others.

## What must stay as it is

- **A call record has no room for what was sent.** It has codes, times and a duration. One is
  written for every call at every seam, so whatever it could carry would be in every log and every
  support bundle by the end of the month.
- **A complaint about a value names the field and not the value.** A message about a broken answer
  is where a patient's details would turn up in a log. `issue_paths` makes the names.
- **A configuration has references to secrets and no field for a secret**, so it can be stored,
  shown to an administrator and sent to support. A field that is not known is refused.
- **An adapter does not store anything.** If it could, another vendor would bring another idea of
  when a payment counts as posted.
- **A callback is verified first and read second.** Nothing here reads what a stranger sent.
- **What a vendor can do and what a practice may do are two questions.** For controlled substances
  `Feature::Epcs` answers the first and `is_enrolled_for_epcs` the second.

## Tests

`tests/adapters/contracts.txt` has every contract in words, and `demo.json` has a conversation with
every partner in memory, word for word. If a change here alters one of them, it alters what somebody
else has built on, and that is the question to ask before the file is brought up to date.
