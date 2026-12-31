# `openrunic-hl7v2`

The interface codec. A pure, IO-free HL7 v2 encoder and decoder for the four message types a
practice's interfaces actually carry, and the acknowledgement every one of them is answered with.

| Message | What it says                    | Type              |
| ------- | ------------------------------- | ----------------- |
| ADT     | Something happened to a patient | `AdtMessage`      |
| ORU     | Results came back               | `OruMessage`      |
| ORM     | Orders went out                 | `OrmMessage`      |
| VXU     | Vaccines were given             | `VxuMessage`      |
| ACK     | What became of a message        | `Acknowledgement` |

Each has `decode(raw)` and `encode()`. `Message` reads any other type, answers for its fields, and
writes it back.

It reads and writes strings. It opens no sockets, touches no database and reads no clock, so every
behaviour in it is reproducible from a fixture. Transport belongs to the interface engine;
persistence belongs to the service that files the result.

## The traps this format sets

**MSH is numbered differently from every other segment.** `MSH-1` is the field separator itself and
`MSH-2` the encoding characters, so splitting on the separator puts the sending application where
the standard calls it field 3. A parser that indexes MSH like every other segment reads the sender
as the receiver, and the message still looks plausible. It is handled once, in `message.rs`, so no
caller has to remember it.

**The delimiters are declared per message.** Almost every message says `|^~\&`, and a parser that
assumes so silently mangles the one interface that does not. They are read from each message, and a
message written back keeps its own. One built here uses the usual set.

**Grouping is positional.** Every OBX after an OBR belongs to that OBR until the next OBR appears.
Getting it wrong files a result under the previous order - a wrong value on the right patient, which
is the worst shape of interface defect there is. A result that arrives before any order is dropped
rather than attached to the one that follows it. A message about two patients is refused, and so are
two messages in one text, because all of it would be read as being about the first patient. And so is
a message that names nobody, or names the patient only after a visit, an order, a result or a dose,
which can be somebody else's.

**A patient can have several numbers.** `PID-3` repeats, and one of them can be a social security
number. The first that is marked as a medical record number is read, or the first of all when none is
marked. A hospital marks its own the same way, so whoever connects a partner has to find out which of
its numbers this practice gave out.

**Some absences are assertions and some are not.** A date in `PID-29` with no `Y` in `PID-30` is not
a death notification, and reading it as one puts a date of death on a living person's chart; a `Y`
with no date is one. An amount of `999` in `RXA-6` is the code for "not recorded", not a dose of
nine hundred and ninety-nine units. An unset processing id is read as production, because treating
real traffic as a test is the failure that loses a result silently. Two quotation marks say that a
value which was there is gone, and are read as nothing.

**A date is not an instant.** A date of birth is read as the day that was written, whatever time and
offset came with it. One that moves a day stops matching the patient on the other side.

## Reporting a vaccine

`VxuMessage` is laid out as the CDC's implementation guide for immunisation messaging asks, in the
profile for sending a history, `Z22`. The sender's own identifier for the dose goes in `ORC-3`, where
a registry files it and a later correction finds it. The route and the body site go in `RXR`, which
is there only when the route is known. The two counters at the start of `RXA` are always 0 and 1, and
neither is the number of the dose in its series. The profile asks for the end of a dose beside its
beginning, and here both are the same moment. A registry has numbers from many practices, so the name of
the sending facility stands beside each one this practice gave out.

A dose that was reported by mistake is sent again under the same identifier with the action `D`, and the
registry deletes what it has.

Some of what the guide asks for is not modelled, and a registry that insists on it says so in its
answer: whether the dose was given here or is known from elsewhere (`RXA-9`), and the observations that
can follow a dose, such as who pays for the vaccine.

## What it is lenient about

Segment separators: the standard says carriage return, and this accepts newlines too, because a
sender that uses them is out of conformance and is also most senders at some point, usually because
a file went through a text editor. Unknown escape sequences are carried through verbatim rather than
dropped - `\Zxyz\` is somebody's local extension, and a value silently missing a run of characters
is worse for the person reading the chart than one carrying a sequence they can look up. A test sent
with a name and no code keeps its name. Segments this crate does not model survive a parse and a
re-render with every value as it was sent; only empty fields at the end of a segment are left out.

## Testing

The round trip is the test that matters. A test of the writer asserts the pipes contain what its
author expected; a test of the reader asserts it reads what its author wrote; both pass while a
field is written into a position nothing reads back. The positions a partner depends on are
therefore asserted on the bytes too.

```bash
cargo test -p openrunic-hl7v2
```
