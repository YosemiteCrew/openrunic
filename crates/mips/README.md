# `openrunic-mips`

MIPS scoring: the categories an EMR can compute, and the one it cannot.

| Question                                       | Entry point                                       |
| ---------------------------------------------- | ------------------------------------------------- |
| What is this quality measure worth in points?  | `score_quality_measure(report, benchmark)`        |
| Is this benchmark safe to score against?       | `benchmark_problems(benchmark, higher_is_better)` |
| How did the practice do on interoperability?   | `score_promoting_interoperability(answers)`       |
| What is the score so far, and what is missing? | `composite_score(results, weights)`               |

Pure and IO-free.

## Cost is not computable here, and the score says so

MIPS has four categories. This scores Quality and Promoting Interoperability, and takes the result
for Improvement Activities from the caller.

**Cost is calculated by CMS from submitted claims across every setting a patient was seen in**,
including hospitals and specialists this practice has no record of. No EMR holds that data. One that
produced a Cost score would be inventing it.

So a composite reports the weight it covered and names the categories it did not, and **it never
renormalises the rest to 100**. A number presented as a final score that silently omits thirty per
cent of the weight is the kind of wrong that gets acted on, because it looks exactly like the real
thing and it is the number a practice plans around.

`not_computed` always contains Cost, present rather than absent, so a screen rendering this cannot
leave it out by accident.

## Unscored is not zero

This distinction runs through the whole crate, and every unscored answer names why, because "no
points" has several completely different causes and a practice acts on each of them differently.

- **No benchmark**: nobody has scored this. Obtain the benchmark.
- **No rate**: the measure had an empty denominator. Nothing to score.
- **Below the case minimum**: fewer than 20 eligible patients, where one patient moves the rate by
  five points or more. The number would be noise.
- **Unattested**: nobody asked the practice. Different from a practice that answered no.
- **No eligible acts**: a practice that wrote no prescriptions did not fail to send them
  electronically. Scoring that as zero penalises a case mix.

An unscored measure is left out of the quality category's denominator rather than counted as a
failure, because reporting a practice as performing badly at something it was never measured on is
worse than reporting less.

CMS does count one that was submitted. From the performance year 2023 on, a measure without a
benchmark or below the case minimum earns none of its ten points there, or three for a small
practice, so the quality score CMS works out is usually lower than this one.

An interoperability measure nobody answered, or that had nothing to count, is left out in the same
way. CMS gives that whole category nothing until every required measure is reported, with a yes or at
least one act in the numerator, or an exclusion is claimed for it. The 25 points for the immunisation
registry are there for electronic case reporting as well, which this crate does not know about.

## Benchmarks are supplied, not shipped

Decile boundaries change every performance year and differ by collection type. A build carrying last
year's benchmarks would score this year's care against them and produce a number that looks exactly
like a real one. So they are data the deployment supplies, and `benchmark_problems` checks one before
it is trusted.

The check that matters most is direction. CMS publishes boundaries in the direction of improving
performance, which ascends for a normal measure and **descends for an inverse one**. A benchmark
loaded the wrong way round scores every practice backwards: the best performers get the fewest
points, the worst get ten, and nothing about the output looks wrong.

The year on a benchmark decides one more thing. A scored measure earned at least three points up to
the performance year 2022, and earns what its decile says from 2023 on. Points are whole: the
fraction of a point CMS adds within a decile is not computed.

## What is not here

No submission. This crate says what the numbers are; sending them to CMS is a separate concern with
its own credentials and its own registry.
