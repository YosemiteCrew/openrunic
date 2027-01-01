# `openrunic-i18n`

What openrunic says to people, in every language it speaks: texts, numbers, money and dates.

| Question                                             | Entry point                                               |
| ---------------------------------------------------- | --------------------------------------------------------- |
| Which language does this person read?                | `Language::for_request(cookie, accept_language)`          |
| What does the page say here?                         | `say!(language, "nav.patients")`                          |
| And with somebody's name in it?                      | `say!(language, "shell.signedInAs", name = name)`         |
| And with a number in it?                             | `counted!(language, "….one", "….other", count)`           |
| What will a row of my table say?                     | `message!("chart.tab.summary")`, then `language.text(..)` |
| How is a number written that somebody reads?         | `language.number(1234)`                                   |
| And a dose, or a value from the laboratory?          | `language.exact_number(..)`                               |
| And one that somebody compares, like a claim number? | `verbatim(1234)`                                          |
| An amount, on the screen and for a screen reader?    | `language.money(..)`, `language.money_in_words(..)`       |
| A date for the staff, and one for a patient?         | `language.short_date(..)`, `language.long_date(..)`       |
| A time, the size of a file, several things in a row? | `language.time(..)`, `.file_size(..)`, `.list(..)`        |
| How much of openrunic can be read in Spanish?        | `Language::Es.coverage()`                                 |

A page that names a text that does not exist does not compile. Neither does one that forgets a value
the text needs, or brings one it does not have. The texts are a part of the program, so no file is
read and no name is looked up while somebody waits for a page.

## The files

`languages/` has one folder for each language, and in it one file for each area of the apps. A line
is a text:

```properties
# A note for whoever translates this.
shell.signedInAs = Signed in as {name}
```

Everything after the equals sign is the text, without quotes. `{name}` is a place that is filled in,
and it stands wherever the sentence of the language wants it. A character that cannot be seen is
written as an escape: `\u00a0` is a space where no line may break, and `\u00ad` a place where a long
word may, with a hyphen that is seen only there.

What arrives with a name of its own is not a text in here: the title of a diagnosis, a laboratory
test, an insurer. A translation would be a second name for the same thing, and two screens could
disagree about one record.

`formats.properties` says how the language writes numbers, money, dates and lists. The one in
`languages/en/` explains every line. `currencies.properties` has the symbols of currencies and their
names.

**A new text** goes into `en`, and into every other language that has a file for its area.
`cargo test -p openrunic-i18n` names those that lack it.

**A new language is a new folder and nothing else.** It needs its `formats.properties` and the texts
of an area or two. What it lacks is shown in English, and a currency it does not name by its three
letters. A mistake stops the build with the file and the line: a name that English does not have, a
place that got lost, a text without words, a year of eleven months.

A region is a folder as well, and holds only what it says in its own way: `es-MX` falls back to `es`
before it falls back to English.

## What nobody translates alone

`assistant`, `chart`, `clinical`, `encounter`, `insurance`, `orders` and `results` are clinical, and
exist in English only. A wrong clinical word is more dangerous than an English one that somebody has
to work through. These areas wait for a person who speaks the language and works with patients, and
a test refuses a translation until then. Whoever has done that work changes the test with it.

`patients`, which is the list of patients and the registration, is in English only as well, but nobody
has to wait there: it is only that no one has translated it yet.

## Decisions somebody might undo

**A missing text is shown in the language it was written in.** The other two answers are worse. The
name of the text could stand beside a real allergy. An empty text looks tidy, and that is why it
would reach people: a label without words does not look broken, and the value beside it belongs to
nothing. What is missing is counted by `coverage()` and never claimed.

**The language decides what is one and what is many**, and not `count == 1`. In Russian 21 takes the
words for one. A text has two forms, `.one` and `.other`. A language that needs a third one writes
the second so that it is right for every other number, as in "Results: {count}".

**What is counted or measured is written in the reader's language, and what is compared is written
as it is stored.** The number of a claim is read out over the telephone, pasted and searched for.
Whoever looks for 12345 does not find 12.345, so such a number goes through `verbatim`.

**A dose keeps every decimal.** `number` writes three at most, which is enough for a count or an
average. It would turn a tablet of 0.0625 mg into one of 0.063 mg, and a result of 0.0004 into
nought. What was measured or prescribed goes through `exact_number`. In a clinical text, which is in
English for everybody, it goes through `verbatim`: a comma in an English sentence would be misread.

**A date for the staff has the same order in every language**: the day, the name of the month, the
year. Somebody who reads 08/12 cannot tell August from December, and on a chart that is dangerous. A
patient reads a date the way their language says it.

**What somebody has chosen is only compared.** Anybody can write anything into the cookie, and its
value would end up in an attribute of the page. It finds a language or it does not, and nothing uses
the value itself.

**The formats are in this repository and not in a library.** They are the values of the Unicode CLDR
48 for the languages there are, a few hundred lines for each. A library brings those of every
language in the world.

## How it is tested

The tests in `tests/i18n` read every text in every file and compare it with what the program says.
Those in `src` show what stops the build, and test what no language we have needs yet: other plurals,
other digits, other groups. None of them has to change for a new language.
