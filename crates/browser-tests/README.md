# `openrunic-browser-tests`

What only a real browser can show: that the working day of a practice can be walked from the first booking to
the last payment, that nothing runs out of a page on a telephone, that every component keeps the accessibility
rules, and that what a page says about speech is what the browser can do.

```sh
cargo run -p openrunic-browser-tests              # everything
cargo run -p openrunic-browser-tests -- phone     # what has this word in its name
cargo test -p openrunic-browser-tests             # the harness itself
```

It needs Chrome or Chromium, `curl` and `tar`, and the two apps built. It starts the apps, walks through them
and stops them again. What it saw is in `target/browser-tests`: `report.json`, what the apps printed, and for
each test that failed a picture, the words of the page and the steps up to there.

| Suite             | Where               | What                                                                        |
| ----------------- | ------------------- | --------------------------------------------------------------------------- |
| `required-routes` | desk                | Every screen the day is walked on is there.                                 |
| `clinical-day`    | desk, tablet, phone | Eleven scenes, from booking to the audit trail, each screen with axe rules. |
| `layout`          | desk, tablet, phone | The rail beside a screen, and the rows of the inbox.                        |
| `portal`          | 1280 by 720         | Being signed in, dictation, and reading an answer aloud.                    |
| `portal-layout`   | desk                | What may be broken over two lines and what may not.                         |
| `portal-screens`  | desk, phone         | No screen is wider than the window, whatever the record holds.              |
| `components`      | desk, phone         | Every example of the design system's gallery, with every axe rule.          |

It ends with 0 if everything was well, with 1 if a page was wrong, and with 2 if nothing can be said, because an
app or the gallery is not there, there is no browser, or the accessibility rules could not be fetched. Nothing is
skipped in silence: what this computer cannot do, such as speaking when it has no voice, is named, and in the pipeline
(`CI=true`) it fails.

## Settings

| Setting                         | What it is for                                                                 |
| ------------------------------- | ------------------------------------------------------------------------------ |
| `OPENRUNIC_E2E_BROWSER`         | Another browser than the one that is installed in the usual place.             |
| `OPENRUNIC_E2E_FOLDER`          | Another checkout to start the apps from.                                       |
| `OPENRUNIC_E2E_PORT`            | Where the staff app is started, 3100 if nothing else is said.                  |
| `OPENRUNIC_PORTAL_E2E_PORT`     | The same for the portal, 3300.                                                 |
| `OPENRUNIC_E2E_BASE_URL`        | A staff app that runs already. None is started then.                           |
| `OPENRUNIC_PORTAL_E2E_BASE_URL` | The same for the portal, which has to ask the API at the next one.             |
| `OPENRUNIC_PORTAL_E2E_API_PORT` | Where the tests answer in the place of the portal's API. Any free port if not. |
| `OPENRUNIC_E2E_SIGN_IN=page`    | Sign in on the page for it, instead of bringing a session that is sealed here. |
| `OPENRUNIC_E2E_GALLERY_URL`     | The gallery of the design system. Without it no component is looked at.        |

## The gallery

The list of components is read from the page, so an example is tested as soon as it is listed. The page has a
link for each example, called by the component and the example: `Button: Primary`. Behind the link is a page with
that example and nothing else, on the ground it is made for. An example that shows nothing fails. One about a
narrow place puts itself into an element with `data-testid="overflow-wrapper"`, and fails when it runs out of it. If
it is called `No overflow ...`, it fails as well when there is no title and no value in that place.

A web server may have the gallery, or a folder. Nothing has to run for the second:

```sh
cargo run -p openrunic-ui --bin openrunic-gallery -- --write target/gallery
OPENRUNIC_E2E_GALLERY_URL="file://$PWD/target/gallery/index.html" \
  cargo run -p openrunic-browser-tests -- components
```

## Writing a test

A test reads like somebody telling what they do. Elements are found the way people and their screen readers find
them, by role and name, by label or by text; a class is the last resort. Every step waits until it can be done,
and says what was there instead when it cannot.

```rust
page.press(&button("Find available"))?;
page.press(&button(matching(r"^Book \d\d:\d\d with")).first())?;
page.sees(&dialog("Book appointment"))
```

- **Exactly one element fits**, or the step fails and lists them. A second "Save" that appears one day should be
  noticed, and not pressed or passed over by chance. `.first()` and `.inside(..)` say what is meant.
- **What cannot be seen is not there**, whether it is hidden, has no size, or is inside something transparent. To be
  gone, something with a name must not be read out by a screen reader either.
- **What nobody expected fails as well**: an error in the console, a script that throws, a request that fails or
  is answered with 400 or more. A test that is about such a thing says so with `tolerates`.
- **A broken accessibility rule fails at the end** and not at once, because the day behind it is worth knowing
  about, too. `Wanted::tolerated` takes a rule together with the reason, and both are in the report.

## Decisions somebody would otherwise undo

**The walks are a program and no part of `cargo test`.** They need two built apps and several minutes. As tests
they would have to pass without having looked at an app whenever there is none, and a check that passes without
looking is worse than none.

**The browser is driven by a small client of our own.** Fewer than fifty commands go to it over a pipe. The crates
that exist bring between 110 and 150 others, and what takes the work here would still be ours: finding by the
accessibility tree the way people are told of a page, and saying what was there instead.

**The accessibility rules are fetched, not kept.** `src/accessibility.rs` names the version and its checksum. A
run that cannot have exactly these rules ends with 2.

**An app that runs already is not used by accident.** If something answers where an app is to be started, the
run ends. Yesterday's app in the background would otherwise be tested in place of today's.

**Nothing outlives a run**, whatever becomes of it: the browser and the apps belong to a small shell that ends
them as soon as this program is gone.

**Three screens may be too pale for now.** `TOO_PALE` in `tests/apps/support.rs` names them and says why. A
fourth fails.

## How the harness is tested

`cargo test` drives the same browser through pages made up for one test each: that the right element is found and
the wrong one is not, that a step waits and what it says when it gives up, that a mouse, its wheel and the keys do
what they do in a hand, that a page that is broken fails, and that a run leaves behind what somebody needs who was
not there. What the portal is answered with is read by the API's own types, so it is something the API can say.
