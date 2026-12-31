# `openrunic-api-core`

What every group of routes of the API is built on: who is asking, what they may see and change, and
what is written down about it.

A route is an ordinary `async fn`. Its first argument is the `Caller`, which is whoever is asking and
at the same time the only way to a row. What a function reads through it is already narrowed to the
practice, to the sites that were granted and to patients they look after. What it writes is checked
against the same limits, and both are in the audit trail when the request is over. So the short way to
write a route is the right one, and most of what could be forgotten cannot be written.

```rust
async fn read(caller: &mut Caller, Id(id): Id) -> Result<Json<PatientAnswer>, Problem> {
    Ok(Json(caller.read::<Patient>(id).await?.into()))
}
```

`crates/api-patients` is a whole group written this way, and the crate to copy from. The kinds of
routes it does not have are in `tests/api-core/reports.rs` of this crate: rows that belong to another
row, a step from one state to the next, a service outside the practice, a stream, and FHIR. Every
example below is taken from one of the two.

## A group of routes

A group is a crate, `openrunic-api-<group>`. It has

- one module for each kind of thing, with what is sent and answered at the top and the functions that
  serve it below,
- a module `path` with every address,
- a function `routes()` that gives all of its routes.

It depends on this crate, on `openrunic-database`, `openrunic-schema` and the crates that know the
subject, and not on another group. What two groups need goes into the crate of the subject, or here. There
is one exception: `openrunic-api-claims` depends on `openrunic-api-payments`. When a charge is restored or costs more
again, a statement that asked for it goes up in the same step, and what a statement asks for is worked out there from
payments, claims and charges together.

Both apps are written in Rust and use the types and addresses of these crates to ask and to read the
answer. There is no second description of either. So everything in a request or an answer is public,
and nothing of the server is in it.

## Say what is sent and answered

```rust
/// An appointment to book.
#[derive(Clone, Debug, Deserialize, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAppointment {
    /// Where it is.
    pub facility_id: Uuid,
    /// Who it is for. Without a patient the time is only taken.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patient_id: Option<Uuid>,
```

- **Names.** `PatientAnswer` is what is answered, `NewPatient` a body that adds one, `PatientChange` a
  body that changes one, and `PatientQuery` the query of the list.
- **Every one of them derives `Serialize` and `Deserialize`,** whichever of the two the server needs.
  The app needs the other.
- **A field has the name of its column.** Then the whole body can be written into the table as it is.
- **Limits stand at the field:** `#[schemars(length(min = 1, max = 256))]`, `range`, `email`. They are
  checked before the function runs and published in the OpenAPI document. What else can be said about a
  value is in the README of `crates/schema`.
- **An `Option` in a body has `#[serde(skip_serializing_if = "Option::is_none")]`.** Left out means "as
  it was", and `null` is refused. In a query and in an answer it needs nothing.
- **A list of values is the enum of `crates/database`,** and never a copy of it.
- **Nobody has to say that other fields are refused.** They are, everywhere.
- A comment at a field is for whoever works on the apps. It is not published.

A rule about two fields goes into `Rules`, which every body implements, if only with `{}`.

```rust
impl Rules for NewAppointment {
    fn check(&self, broken: &mut Broken<'_>) {
        broken.unless(self.end > self.start, "end", ENDS_AFTER_IT_STARTS);
    }
}
```

A rule that needs more than the body, such as the row it is about, is an `if` in the function, and
`Problem::invalid("end", "…")` says the same as a rule would.

## Say where it is

An address is written once. The app asks at `path::appointment(id)`, and the route is at
`path::appointment("{id}")`.

```rust
/// One appointment.
#[must_use]
pub fn appointment(id: impl Display) -> String {
    format!("{APPOINTMENTS}/{id}")
}
```

`with_query(path, &query)` puts a query behind an address.

## Describe a route

Most tables have the same four routes: a list, one of them, a new one, and a change. `Resource` has
their names and permissions, and says the same about them everywhere.

```rust
const APPOINTMENTS: Resource = Resource {
    path: path::APPOINTMENTS,
    one: "appointment",
    many: "appointments",
    operation: "Appointment",
    tag: "appointments",
    read: Permission::AppointmentRead,
    write: Permission::AppointmentWrite,
};
```

```rust
        APPOINTMENTS
            .create(book)
            .titled("Book an appointment.")
            .says(201, "The booked appointment."),
```

Any other route is described in full.

```rust
        Route::new(
            Method::POST,
            step("{id}", "release"),
            needs(Permission::ResultWrite, release),
            About {
                operation: "releaseReport",
                tag,
                summary: "Release a report.",
                description: "",
                answers: &[(200, "The report.")],
            },
        )
        .says(409, "The report is not preliminary."),
```

Who may use it is part of what serves it, so there is no route without it.

| Who                           | What serves them                                                     |
| ----------------------------- | -------------------------------------------------------------------- |
| Whoever has a permission      | `needs(Permission::ResultRead, function)`, and `.and(…)` for another |
| Whoever has signed in         | `signed_in(function)`                                                |
| Everybody, also without token | `anyone(function)`, which gets a `Visitor` and so cannot reach a row |

A permission that depends on what was asked for is asked for inside, with `caller.needs(permission)?`.
`caller.may(permission)` is for an answer that has more in it for some than for others.

What the inputs are, what is answered, and the problems that every such route has are read off the
function. The rest is said here.

| To say                                             | Use                          |
| -------------------------------------------------- | ---------------------------- |
| Another summary, or more about it                  | `.titled(…)`, `.describe(…)` |
| What a status means, also 409 or another 404       | `.says(409, "…")`            |
| What the identifier in the path is                 | `.id_is("…")`                |
| Something the functions of the group share         | `.with(Arc::new(…))`         |
| That half a minute is not enough                   | `.may_take(…)`               |
| That it is not in the document: FHIR and CDS Hooks | `Route::unlisted(…)`         |

## Read the request

Up to three inputs come after the `Caller`, the body last. A function that runs has got what it asks
for. Whoever sent something else has got a list of everything that is wrong with it.

| Input               | What it is                                                                          | Refused with |
| ------------------- | ----------------------------------------------------------------------------------- | ------------ |
| `Id(id)`            | The identifier in the path                                                          | 400          |
| `Named(name)`       | What the path calls something that has a name of its own, such as `CMS165`          | 400          |
| `Query(query)`      | The query string as a `PatientQuery`; a parameter that is sent twice is refused     | 400          |
| `Body(new)`         | The body of a request that adds or starts something                                 | 400, 422     |
| `Change(change)`    | The body of a `PATCH`, with at least one field in it                                | 400, 422     |
| `MaybeBody(…)`      | A body that may be left out. `MaybeBody<Nothing>` is for a step that needs none     | 400, 422     |
| `AnyJson(value)`    | JSON that the function checks itself, such as a FHIR resource                       | 400          |
| `Outside<T>`        | A service outside the practice, see below                                           |              |
| `Shared(thing)`     | What the group or the server shares                                                 |              |
| `HeaderMap`, `Path` | The other extractors of axum, as `openrunic_api_core::axum`, for a route not listed |              |

A list has its paging and a direction in the query. `Paging`, `Direction`, `Flag` for yes or no and
`Ids` for a set of identifiers are here.

```rust
pub struct AppointmentQuery {
    /// Which page.
    #[serde(flatten)]
    pub paging: Paging,
    /// At this site.
    pub facility_id: Option<Uuid>,
```

## Reach rows

| Question                                  | Way                                                              |
| ----------------------------------------- | ---------------------------------------------------------------- |
| This one                                  | `caller.read::<T>(id)`, a 404 with a sentence when there is none |
| This one, if there is one                 | `caller.find::<T>(id)`                                           |
| One page of those that match              | `caller.list::<T>(&filter, &order, paging)`                      |
| All of them, when they are few            | `caller.all::<T>(&filter, &order)`, `caller.first`               |
| The same without those in closed charts   | `caller.all_open::<T>(&filter, &order, leave_out_closed)`        |
| Whether a closed site has more of them    | `caller.leaves_out::<T>(&filter)`                                |
| What somebody owes, at whichever site     | `caller.across_sites::<T>(&filter, &order)`                      |
| What nobody is shown, only worked with    | `caller.unseen()`, then any of these: it is not noted as read    |
| What has become of an account since then  | `caller.account_moves(patient, after)`, from the audit trail     |
| What belongs to them: lines of a claim    | `caller.parts(&claims, &order)`                                  |
| One page of that: the addenda of a note   | `caller.page_of_parts(&note, &order, paging)`                    |
| Those whose own patient is not closed     | `caller.open_parts::<_, T, Claim>(&remittance, column, &order)`  |
| What they name: the product of a movement | `caller.named_by(&movements)`                                    |
| This one, to change it                    | `caller.hold::<T>(id)`                                           |
| All of those that match, to change them   | `caller.hold_all::<T>(&filter)`                                  |
| A list of people nobody has to look after | `caller.every_chart(purpose)?`, then `list`, `all` or `find`     |
| How many there are of those               | the same, then `count`                                           |
| The audit trail itself                    | `caller.audit_log()?`                                            |

```rust
    let filter = Filter::default()
        .maybe_is("facilityId", query.facility_id)
        .maybe_is("providerId", query.provider_id)
        .maybe_is("patientId", query.patient_id)
        .maybe_is("status", query.status)
        .within("start", query.from, query.to)
        .given(query.ends_after, |filter, moment| {
            filter.after("end", moment)
        });
```

All of them are limited in the same way, by what `src/limits.rs` says about the table. That file is the
only place where it is said whose a row is, to which site it belongs, and what the trail notes about
it. A table that is not in it cannot be read.

- **The practice.** Nothing of another one is there.
- **The site.** A list leaves out rows of sites that were not granted. A row that is asked for by its
  identifier, or a filter that names such a site, is refused with 403. A row that names no site is
  there for all.
- **The patient.** Whoever is asking has to look after everybody whose chart a row is in: be in the care
  team, have seen or be booked for them, have a task about them from somebody else, or work at a site
  they have been to within a year. Otherwise there is "No such patient.", and the attempt is written
  down. A filter that names a patient is asked about in the same way, also when nothing matches it or the
  page is past the last one. A row that is in nobody's chart is not asked about. For what somebody owes and who pays it the
  year does not count, because a bill can be paid long after the last visit: `Limits::of_an_account`.
  One closed chart keeps back the whole page that it is on, because a page with a gap looks like a complete one. What a practice works
  on together would be out of reach for almost everybody that way, so whoever asks with `leaveOutClosed=true` gets the
  rows in open charts, and `leftOut` says how many more there are. Every list with a `Paging` does it. A question that
  names a patient, or one thing in a chart such as a visit, is refused all the same: a number would be about one patient
  there. Nobody has asked for the closed charts, so nothing is written down about them.
- **The reason.** A refusal has a `reason` when it is not the role: `facility` for a site without a grant, `not-staff` and
  `unknown-user` for something that only a member of staff can do, `cosigner` for a note that waits for somebody else,
  `closed-accounts` for a remittance with accounts that somebody cannot open, `scope` for a token that is for some kinds
  of records only. A page tells people by it what they have to ask for.
- **One's own chart.** A patient in the portal finds their own rows, at whichever site they were written,
  and what the practice shares, such as its sites. Of everything else there is none. Of what is in their
  chart they find what is meant for them, whichever program they use: notes that are signed, results that
  are settled, documents that are filed and in no special class, conversations with them, and statements
  that were sent. `for_patients` says it for each table. To change something at a site they need a grant
  for it like everybody else.

`every_chart` is for the few lists that cannot ask for the third: finding a patient, the diary of a day,
declaring an emergency, a number about the whole practice, and an export. Each is a `Purpose` and needs
the permission that belongs to it. `count` shows nobody a row, so nothing is written down about it.

A search that names one chart is not one of them, since whoever sends it knows already whom they want:
FHIR's `Patient?_id=…` and `?identifier=…` go through `caller.list`.

```rust
    let mut diary = caller.every_chart(Purpose::Schedule)?;
    let page = diary
        .list::<Appointment>(&filter, &[order], query.paging)
        .await?;
```

## Write a change

Everything one request does is one transaction. It is kept when the function answers, and undone when
it answers with a problem.

```rust
async fn register(
    caller: &mut Caller,
    Body(new): Body<NewPatient>,
) -> Result<Created<PatientAnswer>, Problem> {
    let patient: Patient = caller.insert(&new).await?;
    Ok(Created::at(path::patient(patient.id), patient.into()))
}
```

```rust
async fn correct(
    caller: &mut Caller,
    Id(id): Id,
    Change(change): Change<PatientChange>,
) -> Result<Json<PatientAnswer>, Problem> {
    let patient = caller.hold::<Patient>(id).await?;
    Ok(Json(caller.update(patient, &change).await?.into()))
}
```

- **`insert` takes anything whose fields are named like the columns:** the body itself, a struct of one's
  own that has the body flattened in it, or `json!({ … })`. A name that is no column is an error. What is
  `None` gets the value the table has for it.
- **`update` takes only what is held.** Nobody else can change the row meanwhile, so what the
  function has decided is still right. Whoever has to wait for a row for more than four seconds is
  told so with a 409. `None` leaves a column as it is, and `.emptying("column")` on the held row
  empties it.
- **Who did it is `caller.user().await?`, and when is `caller.now()`.** The practice has to have a user with the
  number that the sign-in gave, or nothing is signed or written in that name. Neither is ever a field of a body. An
  addendum once took its author from there, and a page sent the author of the note: a correction by one
  clinician then stood under the name of another, for good. Which
  day that is at a site is `day_in(&site.timezone, caller.now())?`, and the site where somebody mainly
  works is `caller.main_site().await?`.
- **A site has to be granted, and a patient has to be there.** Any other identifier that points at
  nothing in the practice is a 422 that names the field. So is one that points into the chart of another
  patient: a claim is for a visit of the patient whom it is about. The few columns that may do that are in
  `limits.rs`, each with its reason. What an old row names already can be sent back with a change.
- **A second one of what there can only be one of is a 409.** The sentence for it is in `limits.rs`.
- **A change that moves a row into another chart needs a relationship there too.** Filing a document is
  the exception, and says so with `.filing()` on the held row.
- **An error of any of these goes on with `?`.** When the database has refused something, the transaction
  is over, and it answers nothing else in it. So nobody tries to write first and looks at the error to
  decide what to do: ask first, or hold what both would have to change.

Rows that belong to another are written with it. Which one they belong to is filled in.

```rust
    let filed: DiagnosticReport = caller.insert(&new.report).await?;
    let results = caller.insert_parts(&filed, results).await?;
```

The row they belong to has to be added or changed first, by the same request, because the entry about it
in the audit trail is theirs too. What is added to one that was there before, such as an addendum to a
signed note, can have an entry of its own as well: `PartOf::ACTION` in `limits.rs` gives it a name.

What can become what is a small function, and `transition` refuses the rest with a 409.

```rust
    let report = caller.hold::<DiagnosticReport>(id).await?;
    let to = DiagnosticReportStatus::Final;
    transition("report", report.status, to, next(report.status))?;
```

A service of somebody else is slow, and it must not hold up the database. So it is handed out only
after everything so far has been kept. What was read before may have changed when it answers, and has to
be held again.

```rust
    let shop = shop
        .after(caller, "Nobody prints for this practice.")
        .await?;
    let number = shop.print(&report.display).await;
    let number =
        number.map_err(|error| Problem::upstream("The print shop did not answer.", error))?;

    let report = caller.hold::<DiagnosticReport>(id).await?;
```

Nothing is held while somebody else is asked, so two requests at once could both find that a letter was not
sent yet, and both send it. Where that matters, `caller.take_turn(id).await?` comes before anything is read:
the second request then waits until the first is over, and sees what it did. If it sees nothing, the service may
have done it all the same and not have said so in time. `caller.had_to_wait()` is true then, and the second
request should be refused instead of doing it once more.

What the service has done cannot be undone from here. A letter that was sent and is not written down is sent
again, so writing it down must not fail because the database has a bad moment just then.
`caller.insist(async move |caller: &mut Caller| …).await?` keeps what the function in it does at once, and
does it anew for up to half a minute when it does not work. The route needs time for that, with `.may_take(…)`.

## Write down what is not a row

No route adds an entry that somebody sent. Whoever could write one could write their own alibi, so the trail
can be read and checked from outside, and nothing more.

Every row that is read, added or changed, every chart that is opened and every refusal is in the audit
trail by itself. What is left is something that is not a row: a document that was put together, an
export, a refusal with a reason of its own.

```rust
    caller.note(Event {
        action: "report.printed",
        target: DiagnosticReport::NAME,
        id: id.to_string(),
        chart: Some(report.patient_id),
        facility: None,
        metadata: json!({ "status": report.status }),
    });
```

| When                                              | Use                                                         |
| ------------------------------------------------- | ----------------------------------------------------------- |
| Together with the rest, or not at all             | `caller.note(event)`                                        |
| A refusal, which stays although the rest does not | `return Err(caller.refuse(event, Problem::forbidden("…")))` |
| The same of the whole route, for who is asking    | `return Err(caller.turn_away(json!({ … }), "…"))`           |
| While something goes on after the answer          | `caller.trail()`, and `trail.note(event).await?` each time  |

What a change is called, and what is noted besides the names of the fields, is in `limits.rs`.

## Answer

| Answer                                | What is sent                                                           |
| ------------------------------------- | ---------------------------------------------------------------------- |
| `Json(answer)`                        | 200                                                                    |
| `Json(page.map(PatientAnswer::from))` | 200, one page of a list                                                |
| `Created::at(address, answer)`        | 201 with `Location`; `Created::without_address` when there is none     |
| `NoContent`                           | 204                                                                    |
| `Either<Json<A>, Created<B>>`         | One of two                                                             |
| `content("application/xml", …)`       | 200 with something that is no JSON, or a stream                        |
| `Response`                            | Any status and header. What is published is what `.says` says about it |

What goes wrong is a `Problem`, and `?` is all it takes. There is one for each kind: `malformed`,
`forbidden`, `not_found`, `conflict`, `invalid`, `validation`, `not_implemented`, `upstream` and
`internal`. An answer never says what went wrong inside or what a partner said; both are in the log
under the number of the request. Whatever writes a line without a `Caller` at hand gets that number from
`current_request()`.

Under `/fhir` the same problem is an `OperationOutcome`. The kind decides the code of its issues, and
`.coded("not-supported")` says it more exactly where a client can do something with that.

A 500 is a mistake of ours. Nothing that is sent may cause one.

## Test it

The feature `testing` has the routes on a copy of the demo practice, which belongs to one test, and
people who use them. The README of `crates/database` says how to start the Postgres it needs.

```rust
    let demo = Demo::new(routes()).await.unwrap();
    let desk = demo.signed_in_as("front-desk");
    let least = json!({
        "mrn": "T-2", "givenName": "Testina", "familyName": "Newcomer", "birthDate": "1990-02-03",
    });
    let answer = desk.post(path::PATIENTS, &least).await;
    assert_eq!(answer.status, 201, "{answer}");
    let registered: PatientAnswer = answer.json().unwrap();
```

| To                                         | Use                                                                            |
| ------------------------------------------ | ------------------------------------------------------------------------------ |
| Be somebody else                           | `demo.signed_in(Principal { facilities: vec![], ..demo.principal("biller") })` |
| Be nobody                                  | `demo.stranger()`                                                              |
| Be the patient in the portal               | `demo.signed_in_as("patient-portal")`                                          |
| Have a partner, or none                    | `Demo::with(routes(), \|server\| server.with(Arc::new(partner)))`              |
| Find a row of the demo practice            | `demo.id_of::<Facility>("code", "SPR")`                                        |
| Add or see rows behind the back of the API | `demo.insert::<T>(&json!({ … }))`, `demo.rows::<T>(&filter)`, `demo.open()`    |
| See what was written down                  | `demo.trail()`, `demo.log()`                                                   |
| Ask over the network, as an app does       | `demo.serve()`                                                                 |

A role that does not exist ends the test, because nobody has it and everything would be refused. When a test
fails, the log of the server is in its output, with the reason for a 500.

The days in the demo practice are days of August 2026, and every test lives on 27 December of that year,
whenever it is run: `.cargo/config.toml` says so, and `Instant::now` keeps to it. A test that needs somebody
who was here yesterday, or a booking for tomorrow, adds a row with a time that it counts from there.

Every group has these tests, besides those about what it does:

- `demo.check_gates().await.unwrap()`. It tries every route without a token, for another practice, with
  each role that may not, with an identifier, a query and a body that are none, and with an identifier
  that is nobody's.
- One that says which permission every route needs, as `a_route_needs_what_it_is_about` in
  `crates/api-patients` does. `check_gates` takes that from the route, so it does not notice a wrong one.
- One that goes through every type. `answer.json::<T>()` fails when the type does not hold everything that
  was sent. `there_and_back::<NewPatient>(&body)` and `query_there_and_back::<PatientQuery>("…")` do for
  requests what the app and the server do together.
- `openapi::document(&routes())` succeeds.

## What is checked for you

Before it compiles, with an example of each in the documentation of this crate:

- that a route says who may use it, and that a function without a `Caller` does not reach a row,
- that a table has limits, and that rows which belong to another are only read through it,
- that a row is held before it is changed,
- that a refusal and an event name their chart, or say that there is none,
- that everything that is sent and answered has a description.

When the server starts, and in the test that makes the document:

- that no two routes share a name, and that no request could be meant for two of them,
- that every answer is explained, and no answer that is never given,
- that a path with an identifier has a function that reads it,
- that a route without a permission says in its description why it needs none.

On every request, before the function runs:

- the token, the practice and the permissions,
- that a token for some of the records only, such as `user/Observation.rs`, is used under `/fhir`. Nothing else
  can tell what kind of record it is asked for,
- the identifier, the query and the body, against what is published,
- how large the body is.

While it runs and after it:

- the practice, the site and the patient of every row that is read or written,
- that whatever a row names is there in the practice, colleagues included, and not in the chart of another patient,
- the entries in the audit trail, in the transaction of the change they are about,
- how long it takes: half a minute from the beginning, and then everything is undone that was not kept
  before a service outside was asked,
- that whoever hangs up does not leave half of it done. A server that is stopped waits for that as well, for
  another half a minute.

## Start it

`crates/api` is the program, and does this.

```rust
let mut variables = Variables::new(|name| std::env::var(name).ok());
let settings = Settings::read(&mut variables);
// A group with settings of its own reads them here, from the same `variables`.
variables.finish()?;

let database = Database::at(&settings.database)?;
let sign_in = SignIn::new(&settings, &database)?;
let server = Server::new(database, sign_in, routes).open_to(settings.origins);
listen(server.router()?, listener, stop).await;
```

`Server::with` hands the routes a service outside the practice or a setting. `/healthz`, `/readyz` and
`/openapi.json` are there without anybody's doing. The settings are described in `src/settings.rs`.
`finish` names everything that is wrong with them at once, and never repeats a value.
