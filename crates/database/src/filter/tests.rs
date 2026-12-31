//! What Postgres is asked. How it goes about it cannot be seen from the rows, only from how long they take.

use super::{Filter, Statement};
use crate::tables::financial::{Claim, ClaimLine};

/// Postgres joins the tables of a question that looks no further than the one around it. One that goes back to the
/// outermost is asked again for every row.
#[test]
fn a_question_looks_no_further_than_the_one_around_it() {
    let sent = Filter::default().is_set("submittedAt", true);
    let sent = Filter::default().whose::<Claim>("claimId", sent);
    let line = r#"EXISTS (SELECT FROM "ClaimLine" AS "tt" WHERE "tt"."tenantId" = "t"."tenantId""#;
    let names = r#" AND "tt"."chargeItemId" = "t"."id""#;
    let claim = r#" AND "tt"."claimId" IN (SELECT "id" FROM "Claim" AS "ttt" WHERE "ttt"."tenantId" = "tt"."tenantId""#;
    let is_sent = r#" AND "ttt"."submittedAt" IS NOT NULL))"#;
    let any = Filter::default;
    for (filter, before) in [
        (
            any().unnamed_by::<ClaimLine>("chargeItemId", sent.clone()),
            " AND NOT ",
        ),
        (any().named_by::<ClaimLine>("chargeItemId", sent), " AND "),
    ] {
        let mut statement = Statement::default();
        statement.filter(&filter);
        assert_eq!(
            statement.sql,
            [before, line, names, claim, is_sent].concat()
        );
    }
}

/// A claim can name the one that it replaces. So the same table can be asked about twice, one question inside the other.
#[test]
fn a_table_can_be_asked_about_inside_a_question_about_itself() {
    let first = Filter::default().unnamed_by::<Claim>("priorClaimId", Filter::default());
    let mut statement = Statement::default();
    statement.filter(&Filter::default().whose::<Claim>("priorClaimId", first));
    let prior = r#" AND "t"."priorClaimId" IN (SELECT "id" FROM "Claim" AS "tt" WHERE "tt"."tenantId" = "t"."tenantId""#;
    let last =
        r#" AND NOT EXISTS (SELECT FROM "Claim" AS "ttt" WHERE "ttt"."tenantId" = "tt"."tenantId""#;
    let names = r#" AND "ttt"."priorClaimId" = "tt"."id"))"#;
    assert_eq!(statement.sql, [prior, last, names].concat());
}
