# openrunic-api-platform

What a practice is set up with, and what can be asked about it as a whole. Users and their roles, roles,
facilities, value sets and the codes that are loaded; the audit trail with a check of it; the quality
measures with their reports; and who is asking.

```text
GET, POST    /bff/v0/users                          GET, POST    /bff/v0/value-sets
GET, PATCH   /bff/v0/users/{id}                     GET, PATCH   /bff/v0/value-sets/{id}
GET, POST    /bff/v0/users/{id}/roles               GET, POST    /bff/v0/terminology
GET, POST    /bff/v0/roles                          GET          /bff/v0/terminology/lookup
GET, PATCH   /bff/v0/roles/{id}                     GET, PATCH   /bff/v0/terminology/{id}
GET, POST    /bff/v0/facilities                     GET          /bff/v0/audit
GET, PATCH   /bff/v0/facilities/{id}                GET          /bff/v0/audit/verify
GET          /bff/v0/role-assignments               GET          /bff/v0/audit/{id}
GET          /bff/v0/user-facilities                GET          /bff/v0/me
GET          /bff/v0/quality/measures
GET          /bff/v0/quality/measures/{id}/report
```

An app takes the addresses from `path` and what is sent and answered from the module of the same name. How
a group of routes is put together is in the README of [`openrunic-api-core`](../api-core/README.md).

## Users and roles

**A role is given at an address of its own, by an administrator, and what was given is never rewritten.**
Giving a role is how somebody could end up with more than they should have. So every condition is checked
in one place: the user, the role and the facility belong to this practice, whoever gives it has that
facility, and the user does not have it already. There is no way to change or remove what was given,
because the entry in the audit trail would then say something else than the row.

**The user is held while somebody looks whether they have the role.** The index of the table cannot see to
it. A role for the whole practice has no facility, and to Postgres two empty facilities are two different
ones, so the second row would be stored.

**The roles in the table are not enforced yet.** What somebody may do comes from the roles in their token.
Every one of these routes says so in its description, because a screen that only listed roles would
promise something that is not there. That goes for the `permissions` of a role as well: they are what the
practice has written down, and no route looks at them.

**Neither the roles nor the facilities of somebody are in the answer about a user.** Nearly every page asks
for users, for the names in it, and would pay for two more questions to the database each time. The roles of
the whole staff are also only for whoever may see roles. So both have a list of their own:
`/bff/v0/role-assignments` and `/bff/v0/user-facilities`.

**The number to prescribe controlled medicines under is never in an answer.** It can be stored and
corrected. Somebody else could write a prescription with it, and the list of users goes to everybody who
picks a clinician from it.

**What names something does not change.** The email address of a user, the key of a role, the code of a
facility, the address of a value set, and the system, code and release of a code: all of them are cited
by rows, tokens and documents that nobody would correct along with them.

**Whoever changes a facility can say which version they have read.** With `unchangedSince`, the `updatedAt`
of what they saw, the answer is 409 when somebody else has changed it since, and nothing is stored. Without
it the one who saves last wins, and would take back what the other has just corrected.

## Who is asking

**Asking who one is leaves no entry in the audit trail.** An app asks on every page, and an entry for each
would bury the ones that somebody looks for. So the answer is made of what the request came with, and the
main site comes from `Caller::main_site`, which tells people about nobody but themselves. `facilityIds` are the
sites that their sign-in names, or nothing when they may use every one, so that an app offers no site that every
question about it would be refused for.

**What an app may show and what the server allows are two things.** The permissions are here so that a
button can be left out instead of failing. Every route asks for its own all the same.

## Codes and value sets

None come with openrunic. The code systems that are used most have licences of their own, and a practice
loads what it has a licence for. A code that was never loaded is a 404 with a sentence for whoever looks
it up. The chart keeps the code and its system either way.

A value set is a list of rules, those of [`openrunic-terminology`](../terminology/README.md). They are
checked when they come in, against the description that is published, and stored as they were sent. A
misspelled rule is refused. Left out quietly it would make the set wider, and the first to notice would
be whoever reads a report made of it.

## The audit trail

**It can be read and checked, and nothing else.** Entries are written along with whatever they are about.
An address to add one or to take one away would make the others worth nothing.

**A trail that was changed is an answer and not an error.** `GET /audit/verify` says 200 with `valid:
false`, the number of the first entry that is wrong, and what is wrong with it. That somebody checked is
an entry too. When it cannot be written, the answer says so in `recorded`, and the finding is told all the
same: a trail that was broken so far that nothing can be added is the one that most needs to be reported.

**One request checks 1,000,000 entries at most.** It reads 10,000 at a time, and each part has to go on
where the one before it ended. With more entries than that `complete` is false, and what was found is true
for these only. The next request goes on from there: `tailSeq` and `tailHash` of the answer are its
`afterSeq` and `afterHash`.

**What is missing at the end leaves no gap.** So whoever keeps the two sees more than whoever checks from
the first entry on. A check that goes on after an entry looks at that one first, and says when it is gone or
is another one now.

**It takes turns.** Such a check has a connection to the database for up to two minutes, and so has a report
of a quality measure. There are ten for everybody, so of these a practice has one at a time. Whoever has waited for
twenty seconds gets a 409.

**Whoever reads the trail makes it longer.** Each page that is read is an entry as well, and moves the others
one further. With `upToSeq`, the number of the newest entry on the first page, the pages after it stay as
they were, and no entry is on two of them.

**The number of an entry is text.** It is a 64-bit number, and a browser counts exactly up to 2^53 only.

## Quality measures

What a measure asks is in [`openrunic-quality`](../quality/README.md). This reads the practice for it.

**A rate is made of everything or not at all.** A practice with more than 20,000 patients gets a 409 with
the number, and so does one that has not loaded a value set, with its address. The codes, the patients
and their charts are read to the end. A report about the first ones, or from half of the codes, would look
like any other.

**Care in a hospice counts for as long as it goes on.** Patients in hospice or palliative care are left out of both measures.
That care often began before the period, so it is asked for by whether it overlaps the period, and not by its first day. One
that is on hold goes on.

**A value set is loaded when it is known which codes it means,** for the list of measures as well as for the
report. A code that a rule lists counts as it stands there and needs no row, because a chart has the same two
things of it: the system and the code. Which codes a family or a whole system has is known only from those that
are loaded. So a set is missing when one of its rules selects none, when it leaves out codes by their family or
their release and one that it lists is not loaded, and when its rules cannot be read. Whether all codes of a family
are loaded cannot be seen here. Whoever loads them has to count.

**A code that its publisher has withdrawn still counts.** The chart it stands in was written while it was
in use.

**What a laboratory has measured counts like what the practice has measured itself.** Which of several values decides
is up to the measure, and never to who has measured it. A laboratory that uses codes of its own sends the LOINC code
beside them, or nobody knows what it has measured.

**What did not happen, what is not final and what was taken back does not count.** Those are diagnoses that were refuted,
visits that were called off or that nobody came to, readings that are registered or preliminary or were cancelled,
everything in a report that was, procedures that were not done, and whatever was entered by mistake. A visit that is only
booked counts, because not every practice marks who has arrived.

**A value comes with everything that was recorded beside it:** its sign, a remark, the code of a failed test and its unit.
A test without a number comes as well. What each of them proves is up to the measure.

**A diagnosis without a first day counts from when it was written down,** and not from when the row was
made. The rows of a practice that brought its charts along are all from one weekend.

**It takes the permission for every facility.** Over some of them the measure would be about other
patients under the same name.

## Tests

They run on a copy of the demo practice and need Postgres, see the README of
[`openrunic-database`](../database/README.md).

```bash
cargo test -p openrunic-api-platform
```
