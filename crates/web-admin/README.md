# `openrunic-web-admin`

The administration of a practice: who works here and what each role allows, the facilities, and the audit trail. How a
page is made is in the README of `crates/app-core`.

| Address               | Module       |                                                                      |
| --------------------- | ------------ | -------------------------------------------------------------------- |
| `/admin`              | `hub`        | a link to each page of the administration                            |
| `/admin/users`        | `users`      | the people who work here: a search, three lists, a table             |
| `/admin/users/{id}`   | `account`    | one of them over that, and the question before somebody is closed    |
| `/admin/users/new`    | `invitation` | adding a colleague, over that                                        |
| `/admin/users/roles`  | `roles`      | what each role allows, over that                                     |
| `/admin/facilities`   | `facilities` | a card for each facility, and a form for one of them or a new one    |
| `/admin/audit`        | `audit`      | the trail with its filters, and the check that nobody has changed it |
| `/admin/audit/{id}`   | `event`      | one event, over that                                                 |
| `/admin/audit/export` | `export`     | every event that the filters find, as a file                         |

`directory` knows who has which role and works where, and `trail` has the words for what stands in the audit trail. The
form builder, the integrations and the pages for developers are in `crates/web-reports`, and so is what the pages of both
share.

## People and roles: what somebody would otherwise undo

**Nobody is asked about what they may not know.** The API writes down every refusal. A page that asked for the roles all the
same, and left them out when the answer was no, would fill the audit trail with refusals that nobody has caused. So a page
reads what whoever looks may do before it asks for roles, staff or patients. Only the trail itself is asked for at once:
without it there is no page. Whoever may not read it is refused once for one look, and not twice.

**What did not come is never called "not available to you".** The first is a failure and the second is a rule. When the names
of the patients do not come, the trail says that it did not load, and there is no file.

**"Not available to you" is not "none".** Somebody at the front desk may see the staff and not their roles. The list says so
in the place where the roles would be. "No role yet" stands only where that is known.

**The roles on these pages open nothing.** What somebody may do is decided by the roles that their sign-in has, and the
rows of the practice are a record beside it. The pages say so wherever they show what a role allows. Nothing changes what a
role allows either, so the table of the capabilities cannot be ticked, and the button below it cannot be pressed.

**Deactivating an account marks it, and the page says that this is all.** The person can still sign in. Whoever has to lock
somebody out must not go home because a page has said "done". That is also why the name has to be typed first, and why the
message has an "Undo".

**Adding a colleague is two calls.** First comes the account and then its role, once for each facility. When only the
second one fails, the form comes back with the account in it, and pressing the button again goes on from there. Without
that the next attempt would be told that the address is taken. The account is read again first, and gets the role only when
it has the address that stands in the form: what is sent could name anybody. Nobody is written to, and the form says so
before the button is pressed.

**A role holds where whoever gives it works,** unless somebody ticks another facility. Without a facility it holds in the
whole practice, and that has to be chosen by hand.

**A form comes back without the lists around it.** When the server goes away in the middle of a change, the list behind the
form is missing, and so are the roles and facilities to choose from. The form is drawn all the same, with everything that was
typed and chosen, and says that nobody knows whether it was saved. A page that only said "no connection" would lose both.

**A search posts its words,** because they are most often a name, and an address stays behind in the history of a computer.
The three lists beside it stand in the address until there are words. The API finds people by their name and their state;
whoever has a role or works at a facility is found here, among all of them.

**The question before somebody is deactivated stands alone.** A panel is above every question in `crates/ui`, so a question
over the account would be hidden by it.

**Where somebody works comes from two places:** the facilities they were assigned to, and those that one of their roles is
narrowed to. Whoever has neither and a role that holds everywhere works at all of them.

## Facilities: what somebody would otherwise undo

**A value can be changed and not emptied.** The API leaves alone what is not said. If the form took an empty field without a
word, the page would say "saved", and the old value would still be there.

**Whoever saves second is told what the first one has saved.** The form knows when the facility was changed last, and the
API refuses a change to an older one. What was typed stays in its fields, with the saved value below each one that
differs. Saving again then counts. When all of it is on record already, it is not somebody else who was faster: the answer got
lost, or the button was pressed twice. The page says "saved" then.

**A code without a name stays in the list.** A practice may have a place of service that is not among the three here. If the
form left it out, correcting the telephone number would change it in passing.

**Opening hours, rooms and the tax number are not there,** because the API has no field for them.

## The audit trail: what somebody would otherwise undo

**An action has a word only when that is exactly what it was.** The trail holds codes, and there are more of them than words.
A note that was changed is not a note that was signed, and an order that is signed again because its report was taken back
was signed by nobody. So the word depends on what the record was and on what it has become. Every other code stands as it was
written down. A word that is nearly right would be a wrong record.

**Nothing is offered that the API never writes.** The answer would be empty, and read as if it had not happened. What the API
writes down by itself has a word in the list of actions from the beginning, because an auditor looks for a refusal before one
is on the page. Every other action is a choice only where it is on the page. The API finds a signature with everything else
that was changed, so its choice has the code and the word.

**A reason is never left out.** The one that somebody gave for an emergency stands above the facts of the event, and why
somebody was refused stands among them. The file has a column for both.

**A question about one chart is never answered with all of them.** An MRN that nobody has finds no events, on the page and in
the file. When the address asks for one chart and the field for the MRN cannot say so, because whoever looks may not know
the patient, a box that is ticked does. The command for emergency access keeps the chart and the days, and drops every other
filter. And a look at a list is an event about several charts, not about none.

**Nothing says "verified" before somebody has checked.** The check reads the chain from its beginning, and not all of it
when it is long. The page says how far it came. One event says where it stands in the chain, and not that the chain is in
order.

**An MRN is typed into a form of its own.** It names a patient, so it is posted, and the address has the identifier of the
patient after that. Everything else that is asked for stands in the address.

**A file has every event that was found, and each of them once, or there is none.** It is not the page that somebody sees.
Above 10,000 events the page asks for a shorter time, because a file in which something is missing would look whole.

**The pages after the first one are those of the trail as it was then.** Whoever reads the trail is written down in it, and
each new event would move an old one to the next page. So the address says in `up_to` which was the newest, and a file that is
asked for there ends with the same event. One that is asked for on the first page ends with the newest of that moment.

**The page does not say that the export was written down.** The API writes down that the events were read, and knows nothing
of a file.

**Without dates it is the month in which somebody looks.** Both days count, and a day is a day in UTC, as on every page.

## Tests

`tests/web-admin` uses the pages like somebody with a keyboard, on the demo practice of 12 August 2026 with the real API
behind it. Where the API has to fail, or has to have more events than the practice, a stand-in answers in front of it.
