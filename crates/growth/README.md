# `openrunic-growth`

Growth percentiles, from the CDC 2000 growth charts.

| Question                             | Entry point                                       |
| ------------------------------------ | ------------------------------------------------- |
| Where is this child for their age?   | `percentile_for(measure, sex, value, age_months)` |
| Is this weight right for the length? | `weight_for_length(sex, weight_kg, length_cm)`    |
| What does the line look like?        | `chart.curve(sex, percentile)`                    |
| The maths on its own                 | `lms::Lms`, `lms::percentile_of`, `lms::z_of`     |

A measurement on its own says nothing about a child. Ten kilograms is a thriving one-year-old and a
four-year-old in trouble, and the only way to tell is against a reference, which is why a paediatric
chart without percentiles is a list of numbers nobody can act on.

## Where the numbers come from, and why you can trust them

`reference/` holds the CDC's own published parameters, one file for each chart, under the CDC's file
names and in its layout: the first five columns of what it publishes. They are not typed in and not
adjusted. The crate reads them as they are, so there is no second copy to keep in step.

The CDC publishes percentiles beside the parameters. All 15,342 of them were worked out again from
the parameters when these tables were made, and all of them agreed. A sample of 126 travels with the
tests and is checked on every run, in both directions: a value the CDC publishes as the 5th
percentile has to read back as the 5th, and the line drawn for the 5th has to go through it. That is
deliberately not a snapshot. A snapshot shows that the code still does what it did last week, and
this shows that it does what the CDC says.

To check a table against everything the CDC publishes for it, put the CDC's file in place of the
sample in `tests/growth/published/` and run the tests. They read every percentile column they find.
The same file can also go into `reference/` as it is, because columns past the fifth are not read.

| File            | Chart                               | SHA-256 of the CDC's file                                          |
| --------------- | ----------------------------------- | ------------------------------------------------------------------ |
| `wtageinf.csv`  | Weight, birth to 36 months          | `73221dd4de82eb9a70c1e6dd45c9b9e285fa1a3d7fff4971c3b85c1be6e5feed` |
| `lenageinf.csv` | Length, birth to 35.5 months        | `a334b86bc0ecde80d12cdc172dde17b4390ca53ac372b26dd0d72d8502ac2687` |
| `hcageinf.csv`  | Head circumference, birth to 36     | `bf7e2d7af8fdb336f0b159e480414842136da960ea6a730b7e73d1060b4549e9` |
| `wtleninf.csv`  | Weight for length, 45 to 103.5 cm   | `3dd616c8d11ad8ad5470929477609e6fc44cb2e5f7b95494061e1413a0034249` |
| `wtage.csv`     | Weight, 24 to 240 months            | `3406c9d125bcb69c062a9e84eb8c0209bfe9346542bdc1d308643750dcc241b7` |
| `statage.csv`   | Stature, 24 to 240 months           | `45130d2a9d7c50c54a47e7ba626b66c61d4554bc2d901198cedd9419a53f7251` |
| `bmiagerev.csv` | Body mass index, 24 to 240.5 months | `cbeea0e8d500ee15c652f3fdc45bcd02cb9c15d4d1e86f4d8048bbfea8d166e5` |

They are at `https://www.cdc.gov/growthcharts/data/zscore/` and in the public domain, as works of the
United States federal government.

## Which charts these are, and which they are not

These are the CDC 2000 charts. The CDC itself recommends the **WHO** standards below 24 months,
because those describe how breastfed children in good conditions _do_ grow, and not how a mixed
American sample _did_. This crate uses the CDC's charts from birth to 36 months there instead, and
names the chart on every result, because a percentile whose reference is not stated is one a
clinician cannot weigh. Adding the WHO's is the same shape of work: more files, and a rule for which
one to use.

## Between 24 and 36 months there are two charts

The infant charts run to 36 months and the child charts start at 24, and they disagree by design:
infant charts use length lying down, child charts height standing, and a child measures about a
centimetre less standing up.

Naming what was measured settles it for all but one. `length-for-age` is taken lying down and
`stature-for-age` standing. Head circumference is charted to 36 months and not past it, and body
mass index is not used below 24. `weight-for-age` is the one the name does not settle, and there the
rule is the CDC's: the infant chart below 24 months, the child chart from 24.

## What it refuses

A percentile worked out past the end of a reference is not a cautious estimate; it is a number with
nothing behind it, printed beside numbers that have. So an age outside a chart, a measure that is
not charted at that age, and a measurement that is not a positive number, or so extreme that no score
can be worked out, each give a `Refusal`, which prints as a sentence. Where there is a right question
to ask instead ("the standing measurement, stature-for-age, is the one to ask for") the sentence says
so, because that is the only useful thing to tell somebody holding a tape measure.

An answer has a z-score as well as a percentile. Percentiles run together at the ends: a child at z
-3.4 and one at z -5.1 both read as the 0th, and are in quite different situations.
