# `openrunic-ccda`

The document codec. A pure, IO-free reader and writer of the C-CDA R2.1 Continuity of Care Document,
the format a chart travels in when it leaves this practice for another one, or arrives from one.

| Direction | Entry point                                             |
| --------- | ------------------------------------------------------- |
| write     | `Document::write(&self, gaps: &[(SectionName, Gap)])`   |
| read      | `read(source)`, which gives an `Import` or says why not |

It reads and writes strings. It opens no sockets, touches no database and reads no clock, so every
behaviour in it is reproducible from a fixture. Fetching the chart belongs to the API; filing what
arrived belongs to reconciliation, which is a decision a person makes.

An `Import` is the document and an account of it: for every section, how many entries it had, how
many were read, which were not, why, and where in the source they are, and which came without saying
what they are about. Somebody who goes over an import needs to know what is not in front of them. It
also has every record number in the header, because the one that a practice looks for is its own.

## Nine sections

Allergies, medications, problems, results, vital signs, immunisations, encounters, plan of
treatment, social history. What is in one is written both as a coded entry and as a row in a table,
because the table is what a person has signed for, and is what a receiving system shows when it
cannot place an entry - which is often. Two things are a row and nothing else, because the standard has no
entry for them: a panel in which nothing was measured, and a vital sign that is not a number with a unit.

Each section is declared once, in `src/sections/`, as a `Section` giving its template, its LOINC
code, what a row looks like and what one entry holds in either direction. The wrapper, the title, a
section with nothing in it and finding it again on the way back in are written once in
`src/section.rs` and `src/import.rs`, so a section cannot be subtly different from the other eight.

## What a document of ours says, and what it does not

**What goes on has no end.** To a receiver an end means that something is over, and an end marked
unknown means that it is over and nobody knows since when. So an allergy somebody still has, a
problem still on the list and a medicine still being taken have no end at all.

**Nothing recorded is not the same as not included.** "No allergies recorded." and "Not included in
this summary." send the next clinician in different directions. The caller names what was left out,
and nothing that was left out is in the document in any other form. A section with only a part of what is
recorded says that there is more.

**It says how confidential it is.** A receiver goes by that to decide who may open it. When the
caller does not say, the document says that it is unknown, and not that it is normal.

**A name is not a code.** Most allergies on a real chart were typed in. One of those is written as
the words somebody wrote, marked as having no code, and never in the place where a code goes.

**A gap says what kind of gap it is.** The standard asks for things a chart may not have. What the
practice did not record is marked `UNK`; what these documents do not carry, such as a dose apart
from the instructions or somebody's ethnicity, is marked `NI`, which leaves open whether the
practice knows. A state and a postal code are asked for in the United States only, and so in an address
without a country.

**What the standard has no entry for stands in the table.** A vital sign is a number with a unit there. One
in words, such as "refused", would have a receiver turn the whole document away.

## What it does with one from elsewhere

**It is lenient about what it accepts and strict about what it claims.** Every document comes from
another system with habits of its own, and refusing a whole chart because one part of it was
unfamiliar is no use to anybody. A section is found by its template or else by its code, however
deep it is nested, and one that is missing is an empty list.

**It does not guess.** An entry that does not say what it is about comes back as "Unknown
substance", or whatever it is, and is listed for somebody to look at.

**Only in words is not empty.** Many practices send a table and no entries. Such a section comes
back as one that was not read, with what it says, for somebody to read. One that its sender has
marked as having no information is empty, and has its words as well. When there is a table with rows in it all
the same, it is one to read: ours are like that when they have only vital signs in words.

**"Did not happen" is not read as "happened".** The standard writes a vaccine that was refused, a test
that was not done or a diagnosis that was ruled out like one that was not, with one attribute more.
There is no place on this chart for any of them, so they are left out, and an entry with nothing else
in it is counted as not read.

**What was taken back is not read, nor what is about somebody else.** An entry can be cancelled,
struck out or replaced, and still be in the document. One in the summary of a mother can be about
her newborn. The account says where each of them is, also when it is a part of an entry of which the
rest was read.

**One unreadable date costs one entry.** The rest of the chart is read and the entry is reported. A
date in the header is different: that is who the document is about, and when, and without it the
document is refused.

**It is about one person, or it is refused.** The medicines of two would be in one list, and nobody
could say whose is whose. One person can be in the header twice, because two organisations know
them. Then they have the same name and day of birth, and from each organisation a number of its own.

**One concern can be about several things,** and all of them are read. A problem that has an end is
over, also when somebody is still watching for it. So is a medicine whose end is before the day of
the document, also when it is still marked as taken.

## The XML

The reader takes elements, attributes, text, the five characters XML has names for, and any
character by its number. A document type declaration is refused, because no clinical document needs
one. So is a document of more than 8,000,000 characters or 200,000 elements, or one nested more than
100 deep. Whatever it refuses, it says where, in UTF-16 units from the start of the document.

It takes some things that are not XML by the letter: a prefix nobody declared, an attribute given
twice. It is somebody's chart all the same.

## Testing

The round trip is the test that matters. A test of the writer asserts the XML has the elements its
author expected; a test of the reader asserts it reads what its author wrote. Both pass while a field
is written into an element nothing reads back - the defect this codec is most likely to have, and
the one a receiving practice discovers as a missing allergy.

What is written is also read through another XML parser and held against `tests/ccda/standard.rs`,
which lists the order and the required parts of every element as the published schema and templates
have them. `tests/ccda/sample.xml` is the whole document for one sample chart, for a person to read.

```bash
cargo test -p openrunic-ccda
```
