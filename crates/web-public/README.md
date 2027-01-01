# `openrunic-web-public`

The pages for everybody who has no account: what openrunic is, and what it does for hospitals, for patients
and for developers. How a page is made is in the README of `crates/app-core`.

| Address                                    | Module       |                                                       |
| ------------------------------------------ | ------------ | ----------------------------------------------------- |
| `/en`, `/es`                               | `home`       | what it is, how it is built, what it does not claim   |
| `/en/for/hospitals`, `/es/for/hospitals`   | `hospitals`  | what the staff can do with it, and running it         |
| `/en/for/patients`, `/es/for/patients`     | `patients`   | what the portal shows, and why the format matters     |
| `/en/for/developers`, `/es/for/developers` | `developers` | the API, the assistant, and what a change has to pass |

`/` and `/for/patients` without a language lead to the language that the browser asks for. That is decided in
`crates/web`, which also names these addresses among those that are open to everybody.

A page is a value: its texts, its links and its bands. `page` draws all of them, and `frame` puts the masthead
and the closing band around it.

## What somebody would otherwise undo

**The language is in the address.** Whoever follows a link reads the words that its sender has read. So every
link between these pages comes from `audience::address`: one without the language would change it under the
eyes of somebody who reads.

**The browser itself loads the next page.** Every link between these pages has `data-plain`. The program in the
browser would change the page and its title and nothing else of its head, and a phone shares the address that
stands there: that of the page before.

**A page names itself as the original, and the same page in the other languages as its translations.** The
addresses have no host in front. The project has none that it calls the real one, and a page that names a
host says the wrong thing on every other.

**A demonstration cannot be found.** It shows invented patients, and a search engine cannot tell. With
`OPENRUNIC_DEMO_MODE` these pages ask to be left out as every other page always does. `crates/app-core` sees
to it, and the test is here because only here it makes a difference.

**What is written here is a promise.** The sentences are in `languages/*/marketing.properties` of
`crates/i18n`, and three rules hold for them. What is only planned is on no page but the first: its card says
"Planned" beside the name and leads to the plan, and nobody has to click to learn that it is not there yet.
What openrunic is not is said as `docs/compliance.md` says it, and never softer. And how far the project is
stands beside the first claim of a page, because it is what makes the rest worth believing. A change that
makes one of these sentences wrong is not finished before the sentence is right again.

**The assistant is on the page for developers and on no other.** It is off until somebody turns it on. A first
page that began with it would describe openrunic the wrong way round.

**A link away from here is written out in full,** in `links`. Whoever wants to know whether a page leads to the
real security policy can read it, and does not have to work it out.

**There is no picture for previews, no sitemap and no `robots.txt`.** Nobody has made one yet. Their addresses
answer 404 and do not lead to the page for signing in, because it is a program that asks for them.

## Add a page

A page is a value like the one in `src/home.rs`, a line in `PAGES` in `src/lib.rs`, and its address in every
language in `OPEN` in `crates/web/src/front_door.rs`. When one is missing, the tests of `crates/web` say so. A
language that is new in `crates/i18n` needs its addresses there, and here only the tests have to learn it.

## Tests

`tests/web-public` opens every page in every language, as somebody who has not signed in, with no API behind it. That
the app lets a stranger follow every link between these pages, and never asks for signing in, is tested in
`crates/web`.
