# `openrunic-x12`

The claim codec. A pure, IO-free ASC X12 5010 encoder and decoder for the transactions a practice actually exchanges
with a payer.

| Transaction | Direction | Entry point                                 |
| ----------- | --------- | ------------------------------------------- |
| 837P        | encode    | `claim::encode(&claim, &options)`           |
| 835         | decode    | `remittance::decode(raw)`                   |
| 277         | decode    | `claim_status::decode(raw)`                 |
| 999         | decode    | `acknowledgement::decode(raw)`              |
| 270         | encode    | `eligibility::encode(&inquiry, &options)`   |
| 271         | decode    | `eligibility::decode(raw)`                  |
| 278         | encode    | `authorisation::encode(&request, &options)` |
| 278         | decode    | `authorisation::decode(&transaction)`       |

It reads and writes strings. It opens no sockets, touches no database and reads no clock, so every
behaviour in it is reproducible from a golden file. Transport belongs to the clearinghouse adapter;
persistence belongs to the billing service.

## Why the crate is split in two

The riskiest thing about an EDI codec is not the mapping, it is that envelope bugs and mapping bugs
look identical from the outside. A claim that bounces at the clearinghouse gives you one error
string and no way to tell whether the problem was a wrong diagnosis pointer or a segment count that
was off by one. So the crate is deliberately two layers with a hard boundary:

- **The envelope layer** (`delimiters`, `segment`, `reader`, `writer`) owns ISA/GS/ST framing,
  delimiter detection, control numbers and the three self-check counts. It knows nothing about
  claims.
- **The transaction modules** (`claim`, `remittance`, `claim_status`, `acknowledgement`,
  `eligibility`, `authorisation`) own meaning. They are only ever handed the segments strictly
  between an ST and its SE, with counts and control numbers already reconciled, and they never write
  an envelope.

The consequence is the point: a mapping bug can produce a wrong claim, but it cannot produce a
malformed envelope, and an envelope bug cannot corrupt mapping logic.

## Control numbers and counts

SE01, GE01 and IEA01 are the standard's own checksums, and they are handled in exactly one place
each.

- **On encode**, the writer computes all three from what was actually emitted. No mapper counts
  anything, so no mapper can miscount. Control numbers are supplied by the caller rather than
  generated here, because encoding must stay a pure function and because the billing service owns
  the durable sequence. Any that would not fit the wire is refused, and so is zero, which is almost
  always a counter nobody initialised.
- **On decode**, `read_interchange` reconciles all three plus the three control-number echoes
  (IEA02/ISA13, GE02/GS06, SE02/ST02) before any mapper runs. A document whose self-checks disagree
  with its contents has been truncated, concatenated or re-wrapped somewhere in transport, and it is
  refused rather than partially mapped. Half a posted remittance is worse than none. The same goes
  for a file that holds a second interchange, or a second set of the kind a decoder was asked for:
  a decoder reads one, and reading the first alone would lose the other.

## Errors are an enum, not strings

Every fallible entry point returns `Result<T, Error>`. `Error` has ten variants, each carrying the
values that were compared, so a caller can branch on the failure and a human can read it. Its
`Display` renders one line, used identically by logs, by a claim's status reason and by the screen,
and it names the segment by its place in the whole document.

`Error::kind()` gives each variant a stable name: `empty_input`, `malformed_envelope`,
`unexpected_segment`, `missing_segment`, `missing_element`, `invalid_element`, `control_mismatch`,
`count_mismatch`, `unsupported_transaction` and `encode_precondition`.

## The encoder refuses unpayable claims

`claim::encode` will not emit a document it can tell a payer would reject. Each check corresponds to
a real payer edit, so failing here turns a three-week feedback loop into an actionable error on the
fee sheet:

- one to fifty service lines, and one to twelve diagnosis codes;
- service line sequences one-based and contiguous;
- every diagnosis pointer references a diagnosis that exists, at most four per line;
- at most four modifiers per line, and a positive unit count;
- the NPI of every provider on it is ten digits;
- a replacement or void claim names the payer control number of the claim it acts on;
- a self-insured patient is not also sent as a dependent, and a non-self subscriber has one;
- the patient, whoever that is, has an address, a birth date and a gender;
- **the claim total equals the sum of its lines.**

X12 has no escape character, so a value that contains one of the document's own separators is refused
too. Written out, it would shift every element after it.

What people write in a number to read it more easily is left out: the hyphen of a tax id or a postal
code, the brackets around an area code, the point of an ICD-10 code. So is what the guide takes only in
other cases: the name of a group that has a number, the country of an address in the United States, and
the address, birth date and gender of a policy holder who is not the patient.

One CAS segment holds six adjustment reasons. A seventh starts another segment for the same group, so
what a first payer did not pay is always explained in full.

## Money and dates

Money is integer cents everywhere in this system, because floating-point dollars in a ledger is a
defect waiting for an audit. The conversion to and from X12's decimal dollars happens in `format`,
once, in both directions, and never goes through a float. Amounts keep their sign: 835 reversals and
PLB recoupments are genuinely negative, and stripping the sign there would reverse the direction of
money. Reading an amount rounds half away from zero rather than truncating, because truncation loses
half a cent per line, forever.

A service date is a calendar date, not an instant, so it is a `NaiveDate`. The one instant a document
carries, when it was created, is written in UTC. Formatting it in the server's local zone is how a
claim for a Monday appointment reaches the payer dated Sunday.

## The golden-file corpus

`tests/fixtures/` holds 26 documents. Every encoder is tested by byte-exact comparison against one,
and every decoder by decoding one and asserting what came out. That is deliberate over asserting on
in-memory structures: X12 is a wire format, the payer sees bytes, and an object-graph assertion will
happily pass while emitting a document no clearinghouse will accept. Every well-formed document is
also read back through `read_interchange` and re-emitted through `write_interchange`, and must match
byte for byte.

[`tests/fixtures/README.md`](tests/fixtures/README.md) says what each document exercises that no
other one does, and how one may be changed. The awkward cases are the point of the corpus: multiple
service lines, a dependent patient, secondary coverage with prior-payer adjudication, corrections and
voids, a stacked CAS carrying all six triplets, a denial, a partial payment split across deductible
and coinsurance, a reversal with negative money and provider-level recoupment, and a claim-level-only
remittance with no service lines at all.

All of it is synthetic, every identity is invented, and every document carries `T` in ISA15 so one
that escaped into a transport would be rejected as a test file rather than adjudicated.

## Projections into the database's shapes

A decoded document answers the questions the rest of the system asks, beside the full structure:

- `Remittance::lines()` flattens an 835 into ledger rows. A row is deliberately flat, with a single
  headline adjustment group and reason, because that shape is what keeps the accounts-receivable
  queue a single indexed scan. It is not the system of record for adjudication detail; the decoded
  `Remittance` is. The headline adjustment is the one with the largest absolute amount, ties broken
  by document order, because that is what a biller wants to see first when triaging.
- `ClaimStatus::accepted()` and `rejection()`, and `TransactionAck::accepted()` and `faults()`,
  reduce a 277 and a 999 to the accept-or-reject decision the claim lifecycle acts on, with the
  reason attached when the answer is no.
- `eligibility::Response::summary()` does the same for a 271, reducing a benefit stack to what a
  check-in screen shows. It keeps a refusal separate from an inactive-coverage answer: "we cannot
  find this member" and "this member is not covered" look similar on a screen and are completely
  different facts.
- `authorisation::Decision::is_authorised()` and `is_pending()` keep a pended request apart from both
  a yes and a no. A request the payer could not process at all is no decision: `Answer::rejections`
  says what to correct before it is sent again.

## What this crate does not do

- No code-list validation. CARC, RARC, CPT, ICD-10 and taxonomy codes are passed through as
  strings. Those lists are licensed content and belong to the deployer's terminology service.
- No transport, retry or scheduling.
- No persistence, and no knowledge of the database.
- No batching. One claim per interchange, because batching makes a single malformed claim reject
  the whole batch at the clearinghouse and the tracing cost outweighs the transport saving.

```bash
cargo test -p openrunic-x12
```
