# `openrunic-web-reports`

The numbers of the practice, the forms it has made, and the pages for its integrations and developers. How a
page is made is in the README of `crates/app-core`.

| Address                | Module         |                                                                                      |
| ---------------------- | -------------- | ------------------------------------------------------------------------------------ |
| `/reports`             | `reports`      | the dashboard (`dashboard`) above the report of the visits                           |
| `/reports/visits.csv`  | `visits`       | the same report as a file, with the same filters                                     |
| `/admin/forms`         | `forms`        | the forms and their versions, and the builder (`builder`) or the preview (`preview`) |
| `/admin/forms/new`     | `new_form`     | beginning a form, over that                                                          |
| `/admin/forms/publish` | `publish`      | the question before a version is published, over that                                |
| `/admin/integrations`  | `integrations` | the connections to partners                                                          |
| `/admin/developer`     | `developer`    | keys, apps and subscriptions                                                         |

`fields` knows what a field of a form is made of, `condition` turns the rule that shows one into a sentence and back,
and `drawn` draws numbers as a line or as bars. `shared` is for the other pages of the administration as well.

## Reports: what somebody would otherwise undo

**A number is counted from what the API answers, or it is not there.** Nothing has a number of its own in here. What the
API has no answer for is left out, also when there is room for it: how a number was yesterday (except for the visits,
which have their days with them), and the border above which it is bad. The one border is the 48 hours for signing a note.

**What somebody may not see is missing, and what did not come is said.** The dashboard has numbers from several parts of
the API, and a role sees only some of them. A tile that somebody may not see is not there. When one that they may see did
not come, the whole dashboard says so. A nought in its place would be read as good news.

**A number without what is closed says so.** Hardly anybody may open every chart and every account of a practice. What is
closed to whoever looks is in no number, beside each number stands how much that is, and below them who can open it. The
report cannot tell which of its visits are in closed charts. So one that somebody came to, and for which nothing is
found, says "Not shown" while there are any, and not that nothing was charged.

**The dashboard and the report fail each for itself.** The filters stay where they are, and one can be read without the
other.

**A payer owes what nobody has paid, taken off or left to the patient,** and a second payer no more than the first one has
left. The API says that about each claim, as `openCents`. What is left for a second payer is worked out, and the ages say so
when it is in them. What patients owe comes from the open statements and not from the claims, because a balance is owed once
it was sent to somebody. What two statements ask for is owed once, for as long as the older one says, and without what was
paid since. Then the sums are not what the statements say, and the card says why. Both together are what is owed to the
practice, and no amount is in both. A claim is as old as its service, and a statement stands where the collections have it.

**Money is added in whole cents,** and becomes an amount only when it is written.

**Two currencies are two amounts.** What patients owe has the currency of each statement, and the amounts stand beside each
other. A bar is as long as the largest of them, and "Over 90 days" is marked when anything is owed in one of them, so a credit
in one currency hides no debt in another. Claims have no currency, and what payers owe counts in dollars.

**The report has the visits at the sites that somebody works at,** because the API answers with no others. Its heading says
so, and nobody takes its sums for those of the whole practice.

**The report asks for every visit between two days,** so it covers at most 92 of them. The table shows the first 100. The
sums and the file have all of them, and the page says so.

**A name is there also for whoever sees no patients any more.** Names come from everybody who works or has worked here. Only
the filter leaves out who does not see patients.

**The claims are asked for by the visits,** a hundred at a time, and not by a day. A claim can be made long after its
visit, and all of them since the first day would be the whole of a year for a week of it.

**The state of a claim is the one of the latest that was not voided.** A visit that was charged for and has no claim yet is
"captured".

**A file has all of the visits or there is no file.** A spreadsheet with half of them would look whole. There is none about
more than 92 days either: it would look as if nobody had come. Nothing on the page says that it was saved, because the browser
does, and how many visits are in it stands above the table.

**A day is a day in UTC.** The practice has several sites, and one dashboard for all of them.

## Forms: what somebody would otherwise undo

**A version that was published never changes.** Answers are read against the form that somebody saw when they gave them. So
the first change to a published version begins the next one, which is a draft, and every other change goes into that. The
API holds this. The page only says it in time.

**An old version takes no change at all.** The next version would begin where the old one was, and what came in between
would be gone without anybody having taken it out.

**Every change says which version of the form it is about, and so does publishing.** Two people can draw up the same draft.
The second to save gets what the first has made of it, with their own words still in the fields and what is saved by now
above them. Only "Save field" writes over that. Whoever opens another field instead leaves it as it is.

**One field at a time is open, and what was typed about it goes along with whatever is pressed next.** While it is open, the
kinds in the catalogue, the other fields on the canvas, its own steps and the button that publishes all belong to the form
with its properties. This works without the program in the browser. Whoever has typed nothing and only goes on changes
nothing. Another form, another version and the preview are asked for and not saved, so what was typed and not yet saved
stays behind.

**A rule that has no sentence here is left alone.** "Show when Do you smoke? is Yes" is what can be typed. The engine knows
more, and where a field has more than that the page says that it cannot be edited here. Half of a rule would be worse than
none.

**A choice with new words is a new choice.** Answers keep the value of a choice and not its words. If the value stayed, an
old answer would say something that nobody has answered.

**Whether a version can be published is asked twice.** The page asks the engine itself, so that each mistake is said in the
language of whoever reads it and leads to its field. The API asks the same engine again and has the last word. One thing
the engine takes and the page does not: a field that waits for a choice its list does not have. It would never be shown, and
nobody could change that in a version that is published.

**A form has a name for people and a key for everything else.** The key is made of the name when the form begins and stays
for all of its versions. A name in another alphabet has no letters for a key and gets a number. Two forms cannot have the
same name, because nobody could tell them apart in the list.

## What the API does not have

Connections, keys, apps and subscriptions have no route. Their pages keep their place, say so, and show no row. A button
that would do something is disabled, and the reason stands above it. The only thing that is read is which scopes the server
knows.

The pages never say that a key was closed or a connection was tested. Whoever has to close a key that somebody has got hold
of must not go home because a page has said "Revoked" without having asked anybody.

## For the other pages of the administration

`shared` has the breadcrumb, the row of filters above a table (`filter_bar`), the notice above a control that does nothing
yet (`not_built`), and `known`, which turns "not permitted" into a gap. Their styles are in `STYLES`.
