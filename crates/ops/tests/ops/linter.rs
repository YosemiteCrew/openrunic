//! Every rule is tried on a migration it has to report and on a neighbour it has to leave alone. A
//! linter that is only tested on the bad case could as well report everything, and one that does is
//! switched off within a month.

use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

use openrunic_ops::{
    Error,
    migrations::{Finding, Migration, Report, Rule, lint, read},
};

use crate::support::{Folder, Installation};

/// The tables the migrations below go on to change.
const BASELINE: &str = r#"
    CREATE TABLE "Patient" (
      "id" TEXT NOT NULL,
      "mrn" VARCHAR(64) NOT NULL,
      "balance" NUMERIC(10,2) NOT NULL DEFAULT 0,
      "note" TEXT,
      "visits" INTEGER NOT NULL DEFAULT 0,
      CONSTRAINT "Patient_pkey" PRIMARY KEY ("id")
    );
    CREATE TABLE "Legacy" ("id" TEXT NOT NULL);
"#;

/// Reviews these migrations, in this order.
fn review(history: &[&str]) -> Report {
    let migration = |(index, sql): (usize, &&str)| Migration {
        name: format!("2026{:02}01000000_step", index + 1),
        sql: (*sql).to_owned(),
    };
    lint(
        &history
            .iter()
            .enumerate()
            .map(migration)
            .collect::<Vec<_>>(),
    )
}

/// What is found in the last of these migrations.
fn found_in_last(history: &[&str]) -> Vec<Finding> {
    review(history).0.pop().unwrap().findings
}

/// The rules a migration breaks, when the tables above are already there.
fn rules(sql: &str) -> Vec<Rule> {
    let findings = found_in_last(&[BASELINE, sql]);
    findings.iter().map(|finding| finding.rule).collect()
}

#[test]
fn a_migration_that_only_adds_is_left_alone() {
    let harmless = [
        // The first migration itself: a table nobody has rows in can refuse null.
        BASELINE,
        r#"ALTER TABLE "Patient" ADD COLUMN "email" TEXT;"#,
        r#"ALTER TABLE "Patient" ADD COLUMN "active" BOOLEAN NOT NULL DEFAULT true;"#,
        r#"ALTER TABLE "Patient" ADD COLUMN "initials" TEXT NOT NULL GENERATED ALWAYS AS (left("note", 2)) STORED;"#,
        r#"CREATE TABLE "Note" ("id" TEXT NOT NULL); CREATE INDEX "Note_id_idx" ON "Note"("id");"#,
        r#"ALTER TABLE "Patient" ALTER COLUMN "mrn" DROP NOT NULL;"#,
        r#"ALTER TABLE "Patient" ALTER COLUMN "mrn" SET DATA TYPE TEXT;"#,
        r#"ALTER TABLE "Patient" ALTER COLUMN "visits" SET DATA TYPE BIGINT;"#,
        r#"ALTER TABLE "Patient" ALTER COLUMN "balance" SET DATA TYPE NUMERIC(12,4);"#,
        r#"ALTER TABLE "Patient" ALTER COLUMN "note" SET DEFAULT ''; ALTER TABLE "Patient" ALTER COLUMN "note" SET NOT NULL;"#,
        r#"ALTER TABLE "Patient" DROP CONSTRAINT "Patient_pkey";"#,
        r#"ALTER TABLE "Patient" ALTER CONSTRAINT "Patient_fkey" DEFERRABLE;"#,
        // A constraint is not a column, whatever words are in it.
        r#"ALTER TABLE "Legacy" ADD CONSTRAINT "Legacy_pkey" PRIMARY KEY ("id");"#,
        r#"ALTER TABLE "Legacy" ADD PRIMARY KEY ("id"), ADD UNIQUE ("id");"#,
        r#"ALTER TABLE "Patient" ADD CHECK ("note" IS NOT NULL);"#,
        r#"ALTER TABLE "Patient" ADD EXCLUDE USING gist ("note" WITH =) WHERE ("note" IS NOT NULL);"#,
        r#"ALTER TABLE "Patient" ADD FOREIGN KEY ("note") REFERENCES "Legacy" ("id");"#,
        r#"ALTER TABLE "Patient" ENABLE ROW LEVEL SECURITY;"#,
        r#"ALTER INDEX "Patient_mrn_key" RENAME TO "Patient_mrn_idx";"#,
        r#"ALTER TYPE "Status" ADD VALUE 'archived';"#,
        r#"ALTER TABLE "Patient" ALTER COLUMN "unknown" SET DEFAULT 'a';"#,
        // Postgres refuses these, and that is not for a review to say.
        "ALTER TABLE; ALTER TABLE ONLY; DROP TABLE; CREATE TABLE; ALTER TYPE;",
        r#"ALTER TABLE "Patient"; ALTER TABLE "Patient" ADD COLUMN "a"; ALTER TABLE "Patient" ALTER "a";"#,
        // A bracket that is never closed ends with its statement.
        r#"CREATE TABLE "Open" ("a" VARCHAR(5); ALTER TABLE "Open" ALTER COLUMN "a" TYPE TEXT;"#,
        // A step on the way holds nobody's data.
        r#"CREATE TABLE "Step" ("id" TEXT); DROP TABLE "Step";"#,
        r#"CREATE TABLE "Step" ("id" TEXT, "a" TEXT);
           ALTER TABLE "Step" DROP COLUMN "a", ADD COLUMN "b" TEXT NOT NULL, ALTER COLUMN "id" SET NOT NULL;"#,
    ];
    for sql in harmless {
        assert_eq!(rules(sql), [], "{sql}");
    }
}

#[test]
fn a_migration_that_destroys_or_breaks_something_is_reported() {
    use Rule::{DropColumn, DropTable, NotNullWithoutDefault, Rename, TypeNarrowing};
    let reported = [
        (r#"DROP TABLE "Legacy";"#, vec![DropTable]),
        (
            r#"DROP TABLE IF EXISTS public."Legacy" CASCADE;"#,
            vec![DropTable],
        ),
        (
            r#"DROP TABLE "Legacy", "Patient";"#,
            vec![DropTable, DropTable],
        ),
        (r#"DROP TABLE "NeverSeen";"#, vec![DropTable]),
        (
            r#"ALTER TABLE "Patient" DROP COLUMN "note";"#,
            vec![DropColumn],
        ),
        (
            r#"alter table only "Patient" * drop column if exists "note" cascade;"#,
            vec![DropColumn],
        ),
        // The word COLUMN can be left out.
        (r#"ALTER TABLE "Patient" DROP "note";"#, vec![DropColumn]),
        (
            r#"ALTER TABLE "Patient" ADD "ssn" TEXT NOT NULL;"#,
            vec![NotNullWithoutDefault],
        ),
        (
            r#"ALTER TABLE "Patient" ALTER "note" SET NOT NULL;"#,
            vec![NotNullWithoutDefault],
        ),
        (
            r#"ALTER TABLE "Patient" RENAME "note" TO "comment";"#,
            vec![Rename],
        ),
        (
            r#"ALTER TABLE "Patient" ADD COLUMN "ssn" TEXT NOT NULL;"#,
            vec![NotNullWithoutDefault],
        ),
        // A key refuses null as well.
        (
            r#"ALTER TABLE "Patient" ADD COLUMN "number" INT PRIMARY KEY;"#,
            vec![NotNullWithoutDefault],
        ),
        // Neither of these gives an existing row a value.
        (
            r#"ALTER TABLE "Patient" ADD COLUMN "a" TEXT DEFAULT NULL NOT NULL;"#,
            vec![NotNullWithoutDefault],
        ),
        (
            r#"ALTER TABLE "Patient" ADD COLUMN "a" TEXT NOT NULL REFERENCES "Legacy" ON DELETE SET DEFAULT;"#,
            vec![NotNullWithoutDefault],
        ),
        // A value that reads like a default is not one.
        (
            r#"ALTER TABLE "Patient" ADD COLUMN "a" TEXT NOT NULL CHECK ("a" <> 'DEFAULT');"#,
            vec![NotNullWithoutDefault],
        ),
        (
            r#"ALTER TABLE "Patient" ALTER COLUMN "note" SET NOT NULL;"#,
            vec![NotNullWithoutDefault],
        ),
        (
            r#"ALTER TABLE "Patient" ALTER COLUMN "note" SET DEFAULT NULL;
               ALTER TABLE "Patient" ALTER COLUMN "note" SET NOT NULL;"#,
            vec![NotNullWithoutDefault],
        ),
        (
            r#"ALTER TABLE "Patient" ALTER COLUMN "visits" DROP DEFAULT;
               ALTER TABLE "Patient" ALTER COLUMN "visits" SET NOT NULL;"#,
            vec![NotNullWithoutDefault],
        ),
        (
            r#"ALTER TABLE "Patient" ALTER COLUMN "mrn" SET DATA TYPE VARCHAR(8);"#,
            vec![TypeNarrowing],
        ),
        (
            r#"ALTER TABLE "Patient" ALTER COLUMN "note" TYPE INTEGER USING note::integer;"#,
            vec![TypeNarrowing],
        ),
        (
            r#"ALTER TABLE "Patient" RENAME COLUMN "note" TO "comment";"#,
            vec![Rename],
        ),
        (
            r#"ALTER TABLE "Patient" RENAME CONSTRAINT "a" TO "b";"#,
            vec![Rename],
        ),
        (r#"ALTER TABLE "Patient" RENAME TO "Person";"#, vec![Rename]),
        // What nobody has seen before is not known under its new name either.
        (
            r#"ALTER TABLE "Unknown" RENAME TO "Other"; ALTER TABLE "Other" ALTER COLUMN "a" TYPE TEXT;"#,
            vec![Rename, TypeNarrowing],
        ),
        (
            r#"ALTER TABLE "Patient" RENAME "unknown" TO "a"; ALTER TABLE "Patient" ALTER COLUMN "a" TYPE TEXT;"#,
            vec![Rename, TypeNarrowing],
        ),
        // A running version names its types and their values too.
        (
            r#"ALTER TYPE "Status" RENAME VALUE 'open' TO 'active';"#,
            vec![Rename],
        ),
        (
            r#"ALTER TYPE public."Status" RENAME TO "State";"#,
            vec![Rename],
        ),
        (
            r#"ALTER TABLE "Patient"
                 DROP CONSTRAINT "Patient_pkey",
                 ADD COLUMN "price" NUMERIC(10,2) NOT NULL,
                 ALTER COLUMN "note" SET NOT NULL,
                 ADD COLUMN "tags" TEXT[] DEFAULT ARRAY['a', 'b'],
                 DROP COLUMN "mrn";
               DROP TABLE "Legacy";"#,
            vec![
                NotNullWithoutDefault,
                NotNullWithoutDefault,
                DropColumn,
                DropTable,
            ],
        ),
    ];
    for (sql, expected) in reported {
        assert_eq!(rules(sql), expected, "{sql}");
    }
}

#[test]
fn what_is_in_a_comment_or_in_quotes_is_not_a_statement() {
    let harmless = [
        "-- ALTER TABLE \"Patient\" DROP COLUMN \"mrn\";\nSELECT 1;",
        "-- nothing here\n\n/* nor here: DROP TABLE \"Legacy\"; */\n",
        "/* outer /* inner */ DROP TABLE \"Legacy\"; */ SELECT 1;",
        "INSERT INTO t VALUES ('a; DROP TABLE \"Legacy\";');",
        "INSERT INTO t VALUES ('it''s; DROP TABLE \"Legacy\";');",
        r#"INSERT INTO t VALUES (E'it\'s; DROP TABLE "Legacy";');"#,
        r#"INSERT INTO "odd""; DROP TABLE ""Legacy"" VALUES (1);"#,
        "DO $$ BEGIN; DROP TABLE \"Legacy\"; END $$;",
        "CREATE FUNCTION f() RETURNS void AS $body$ BEGIN; DROP TABLE \"Legacy\"; END; $body$;",
        // What is never closed runs to the end, as it would in Postgres.
        "/* never closed\nDROP TABLE \"Legacy\";",
        "INSERT INTO t VALUES ('never closed; DROP TABLE \"Legacy\";",
        "CREATE FUNCTION f() AS $body$ BEGIN; DROP TABLE \"Legacy\";",
        "",
    ];
    for sql in harmless {
        assert_eq!(rules(sql), [], "{sql}");
    }
}

#[test]
fn what_follows_a_comment_or_a_quote_is_a_statement_again() {
    let reported = [
        "/* outer /* inner */ still outer */ DROP TABLE \"Legacy\"",
        "SELECT 1; -- a comment\nDROP TABLE \"Legacy\";",
        // A comment separates words as well as a blank does.
        "DROP/* why */TABLE/**/\"Legacy\";",
        "INSERT INTO t VALUES ('it''s'); DROP TABLE \"Legacy\";",
        r#"INSERT INTO t VALUES ('C:\'); DROP TABLE "Legacy"; SELECT 'x';"#,
        r#"INSERT INTO t VALUES (E'\\'); DROP TABLE "Legacy"; SELECT 'x';"#,
        "DO $a$ BEGIN; $$ END $a$; DROP TABLE \"Legacy\";",
        // Neither of these signs opens a quote.
        "SELECT * FROM t WHERE id = $1; DROP TABLE \"Legacy\"; SELECT $1;",
        "SELECT $1$; DROP TABLE \"Legacy\"; SELECT $1$;",
        "SELECT a$b$ FROM t; DROP TABLE \"Legacy\"; SELECT a$b$;",
        "SELECT $a b$; DROP TABLE \"Legacy\"; SELECT $a b$;",
        // Editors put this in front of a file, and it is not part of the first word.
        "\u{feff}DROP TABLE \"Legacy\";",
    ];
    for sql in reported {
        assert_eq!(rules(sql), [Rule::DropTable], "{sql}");
    }
}

#[test]
fn a_finding_is_on_the_line_its_statement_starts_on() {
    let places = [
        ("\n\n\nDROP TABLE \"Legacy\";", 4),
        ("/* one\ntwo\nthree */\nDROP TABLE \"Legacy\";", 4),
        (
            "SELECT 'one\ntwo', $$three\nfour$$;\n-- five\n\nDROP\nTABLE \"Legacy\";",
            6,
        ),
    ];
    for (sql, line) in places {
        assert_eq!(found_in_last(&[BASELINE, sql])[0].line, line, "{sql}");
    }
}

#[test]
fn names_are_compared_as_postgres_does() {
    // Without quotes a name is in small letters, so the first two are the same table and the third
    // is another one.
    let history =
        r#"CREATE TABLE Visit ("id" TEXT); DROP TABLE VISIT; CREATE TABLE "Visit" ("id" TEXT);"#;
    assert_eq!(rules(history), []);
    let findings = found_in_last(&[r#"CREATE TABLE "Visit" ("id" TEXT); DROP TABLE Visit;"#]);
    assert_eq!(
        findings[0].message,
        "Drops table \"visit\", destroying every row in it."
    );
}

#[test]
fn a_type_change_is_only_safe_when_every_value_is_known_to_fit() {
    let safe = [
        ("TEXT", "TEXT"),
        ("TEXT", "   text   "),
        ("INTEGER", "int4"),
        ("bool", "BOOLEAN"),
        ("character varying(20)", "VARCHAR(20)"),
        ("decimal(10, 2)", "NUMERIC(10,2)"),
        ("double precision", "FLOAT8"),
        ("timestamp with time zone", "TIMESTAMPTZ"),
        ("TIMESTAMP(3) WITHOUT TIME ZONE", "TIMESTAMP(3)"),
        ("TIME WITH TIME ZONE", "TIMETZ"),
        ("TIME WITHOUT TIME ZONE", "TIME"),
        ("public.\"Status\"", "\"Status\""),
        ("VARCHAR(50)", "VARCHAR(100)"),
        ("VARCHAR(50)", "VARCHAR"),
        ("VARCHAR(50)", "TEXT"),
        ("TIMESTAMP(3)", "TIMESTAMP(6)"),
        ("CHAR(4)", "CHARACTER(5)"),
        ("CHAR", "VARCHAR"),
        ("CHAR", "CHAR(2)"),
        ("CHAR(10)", "BPCHAR"),
        ("CHAR(10)", "TEXT"),
        ("SMALLINT", "INTEGER"),
        ("SMALLINT", "BIGINT"),
        ("INTEGER", "BIGINT"),
        ("REAL", "DOUBLE PRECISION"),
        ("FLOAT(24)", "FLOAT(53)"),
        ("BIT VARYING(8)", "VARBIT(16)"),
        ("NUMERIC(10,2)", "NUMERIC(12,4)"),
        ("NUMERIC(10,2)", "NUMERIC"),
        ("TEXT[]", "TEXT[]"),
        ("INTEGER[]", "INT4 ARRAY"),
        ("INTEGER[3]", "INT[]"),
        ("VARCHAR(20)[]", "VARCHAR(30)[]"),
        ("geometry(Point,4326)", "GEOMETRY(POINT, 4326)"),
    ];
    let unsafe_ones = [
        (
            "VARCHAR(100)",
            "VARCHAR(50)",
            "from VARCHAR(100) to VARCHAR(50)",
        ),
        ("TEXT", "VARCHAR(50)", "from TEXT to VARCHAR(50)"),
        ("VARCHAR", "VARCHAR(50)", "from VARCHAR to VARCHAR(50)"),
        ("VARCHAR(5)", "CHAR(5)", "from VARCHAR(5) to CHAR(5)"),
        ("CHAR(5)", "VARCHAR(10)", "from CHAR(5) to VARCHAR(10)"),
        ("CHAR(10)", "CHAR", "from CHAR(10) to CHAR(1)"),
        ("BIGINT", "INTEGER", "from INT8 to INT4"),
        ("DOUBLE PRECISION", "REAL", "from FLOAT8 to FLOAT4"),
        // The first keeps eight digits in front of the decimal point and the second seven, although
        // it has more of them.
        (
            "NUMERIC(10,2)",
            "NUMERIC(11,4)",
            "from NUMERIC(10,2) to NUMERIC(11,4)",
        ),
        (
            "NUMERIC(10,2)",
            "NUMERIC(10,1)",
            "from NUMERIC(10,2) to NUMERIC(10,1)",
        ),
        ("NUMERIC", "NUMERIC(10,2)", "from NUMERIC to NUMERIC(10,2)"),
        ("DECIMAL(5)", "NUMERIC(4)", "from NUMERIC(5) to NUMERIC(4)"),
        ("TEXT", "INTEGER", "from TEXT to INT4"),
        ("INTEGER", "TEXT", "from INT4 to TEXT"),
        ("INTEGER", "DOUBLE PRECISION", "from INT4 to FLOAT8"),
        (
            "TIMESTAMP",
            "TIMESTAMP WITH TIME ZONE",
            "from TIMESTAMP to TIMESTAMPTZ",
        ),
        ("BIGINT", "NUMERIC(20,0)", "from INT8 to NUMERIC(20,0)"),
        ("TEXT[]", "INTEGER[]", "from TEXT[] to INT4[]"),
        ("INTEGER[]", "BIGINT[]", "from INT4[] to INT8[]"),
        (
            "VARCHAR(20)[]",
            "VARCHAR(10)[]",
            "from VARCHAR(20)[] to VARCHAR(10)[]",
        ),
        (
            "VARCHAR(10)",
            "VARCHAR(20)[]",
            "from VARCHAR(10) to VARCHAR(20)[]",
        ),
        ("SMALLINT[]", "INTEGER", "from INT2[] to INT4"),
        ("SMALLINT", "INTEGER[]", "from INT2 to INT4[]"),
        // These hold exactly what their limit says, so a larger one refuses every value.
        ("BIT(8)", "BIT(16)", "from BIT(8) to BIT(16)"),
        ("VARBIT(16)", "VARBIT(8)", "from VARBIT(16) to VARBIT(8)"),
        (
            "geometry(Point,1)",
            "geometry(LineString,2)",
            "from GEOMETRY(POINT,1) to GEOMETRY(LINESTRING,2)",
        ),
        (
            "\"Status\"",
            "\"Status_new\"",
            "from \"Status\" to \"Status_new\"",
        ),
        (
            "TEXT",
            "TEXT COLLATE \"C\"",
            "from TEXT to TEXT COLLATE \"C\"",
        ),
    ];
    let change = |from: &str, to: &str| {
        found_in_last(&[
            &format!("CREATE TABLE \"A\" (\"x\" {from});"),
            &format!("ALTER TABLE \"A\" ALTER COLUMN \"x\" SET DATA TYPE {to};"),
        ])
    };
    for (from, to) in safe {
        assert_eq!(change(from, to).len(), 0, "{from} to {to}");
    }
    for (from, to, said) in unsafe_ones {
        let findings = change(from, to);
        assert_eq!(findings.len(), 1, "{from} to {to}");
        assert_eq!(findings[0].rule, Rule::TypeNarrowing);
        let said = format!("Changes \"A\".\"x\" {said}, which is not a widening.");
        assert!(
            findings[0].message.starts_with(&said),
            "{}",
            findings[0].message
        );
    }
}

#[test]
fn a_type_ends_where_the_rest_of_the_column_begins() {
    let rest = [
        "NOT NULL",
        "NULL",
        "DEFAULT 'a'",
        "PRIMARY KEY",
        "UNIQUE",
        "REFERENCES \"Legacy\" (\"id\")",
        "CHECK (true)",
        "GENERATED ALWAYS AS ('a') STORED",
        "COLLATE \"C\"",
        "CONSTRAINT \"one\" UNIQUE",
    ];
    for rest in rest {
        let findings = found_in_last(&[
            &format!("CREATE TABLE \"A\" (\"x\" VARCHAR(5) {rest});"),
            "ALTER TABLE \"A\" ALTER COLUMN \"x\" TYPE VARCHAR(6);",
        ]);
        assert_eq!(findings.len(), 0, "{rest}");
    }
}

#[test]
fn an_expression_that_replaces_every_value_is_reported_whatever_the_type() {
    let sql = r#"ALTER TABLE "Patient" ALTER COLUMN "visits" TYPE BIGINT USING 0;"#;
    let findings = found_in_last(&[BASELINE, sql]);
    assert_eq!(
        findings[0].message,
        "Changes \"Patient\".\"visits\" to INT8 with a USING expression, which decides what every \
         value becomes, and the whole table is rewritten under a lock."
    );
    assert_eq!(findings[0].rule, Rule::TypeNarrowing);
}

#[test]
fn a_change_to_something_the_history_never_created_is_reported_rather_than_assumed_safe() {
    let findings = found_in_last(&[r#"ALTER TABLE "Unknown" ALTER COLUMN "x" TYPE TEXT;"#]);
    assert!(
        findings[0]
            .message
            .contains("from its previous type to TEXT")
    );
    assert_eq!(
        rules(r#"ALTER TABLE "Patient" ALTER COLUMN "unknown" TYPE TEXT;"#),
        [Rule::TypeNarrowing]
    );
    // And it is no better known for having been changed before.
    let twice = r#"ALTER TABLE "Patient" ALTER COLUMN "unknown" TYPE TEXT;
                   ALTER TABLE "Patient" ALTER COLUMN "unknown" TYPE TEXT;"#;
    assert_eq!(rules(twice), [Rule::TypeNarrowing, Rule::TypeNarrowing]);
    let added = r#"ALTER TABLE "Unknown" ADD COLUMN "x" TEXT;
                   ALTER TABLE "Unknown" ALTER COLUMN "x" TYPE TEXT;"#;
    assert_eq!(rules(added), [Rule::TypeNarrowing]);
    // A query filled this one, so it is not a new and empty table.
    let filled = r#"CREATE TABLE "Copy" AS SELECT * FROM "Patient"; DROP TABLE "Copy";"#;
    assert_eq!(rules(filled), [Rule::DropTable]);
}

#[test]
fn a_type_is_compared_with_what_the_history_made_of_the_column() {
    use Rule::{Rename, TypeNarrowing};
    let to = |table: &str, column: &str, kind: &str| {
        format!("ALTER TABLE \"{table}\" ALTER COLUMN \"{column}\" TYPE {kind};")
    };
    let steps = [
        // Added, retyped, and added again under the same name.
        (
            r#"ALTER TABLE "Patient" ADD COLUMN "a" VARCHAR(5);"#.to_owned(),
            vec![],
        ),
        (to("Patient", "a", "VARCHAR(6)"), vec![]),
        (to("Patient", "a", "VARCHAR(5)"), vec![TypeNarrowing]),
        (to("Patient", "a", "VARCHAR(6)"), vec![]),
        // One that is there already is neither replaced nor new.
        (
            r#"ALTER TABLE "Patient" ADD COLUMN IF NOT EXISTS "a" VARCHAR(2);
               CREATE TABLE IF NOT EXISTS "Patient" ("a" VARCHAR(2));"#
                .to_owned(),
            vec![],
        ),
        (to("Patient", "a", "VARCHAR(5)"), vec![TypeNarrowing]),
        (
            r#"CREATE TABLE IF NOT EXISTS "Patient" ("id" TEXT); DROP TABLE "Patient";
               CREATE TABLE IF NOT EXISTS "Patient" ("a" VARCHAR(9), "b" TEXT);"#
                .to_owned(),
            vec![Rule::DropTable],
        ),
        (to("Patient", "a", "VARCHAR(10)"), vec![]),
        (
            r#"ALTER TABLE "Patient" DROP COLUMN "b";"#.to_owned(),
            vec![Rule::DropColumn],
        ),
        (to("Patient", "b", "TEXT"), vec![TypeNarrowing]),
        // What is renamed is followed under its new name.
        (
            r#"ALTER TABLE "Patient" RENAME COLUMN "a" TO "c";"#.to_owned(),
            vec![Rename],
        ),
        (to("Patient", "a", "TEXT"), vec![TypeNarrowing]),
        (
            r#"ALTER TABLE "Patient" RENAME TO "Person";"#.to_owned(),
            vec![Rename],
        ),
        (to("Person", "c", "TEXT"), vec![]),
        (to("Patient", "c", "TEXT"), vec![TypeNarrowing]),
        // The name is free again, and the table that takes it is another one.
        (r#"CREATE TABLE "Patient" ("c" BIGINT);"#.to_owned(), vec![]),
        (to("Patient", "c", "INTEGER"), vec![TypeNarrowing]),
    ];
    let mut history = vec![BASELINE];
    for (sql, expected) in &steps {
        history.push(sql);
        let found: Vec<Rule> = found_in_last(&history)
            .iter()
            .map(|found| found.rule)
            .collect();
        assert_eq!(&found, expected, "{sql}");
    }
}

#[test]
fn a_reviewer_reads_what_the_statement_does_and_what_to_do_instead() {
    let folder = Path::new("packages/database/prisma/migrations");
    let sql = "ALTER TABLE \"Patient\" ADD COLUMN \"x\" TEXT;\n\nALTER  TABLE \"Patient\" -- why\n  DROP COLUMN \"note\";\nDROP TABLE \"Legacy\";";
    let report = review(&[BASELINE, sql, "SELECT 1;"]);
    assert_eq!(
        report.describe(folder),
        "Migration safety: destructive statements found.\n\
         \n\
         These are not automatically wrong. They are the half of an upgrade that cannot be\n\
         rolled back, so they need a reviewer to agree the expand step already shipped.\n\
         \n\
        \x20 20260201000000_step  [contract]\n\
        \x20   Column dropped  (drop-column)\n\
        \x20     packages/database/prisma/migrations/20260201000000_step/migration.sql:3\n\
        \x20     ALTER TABLE \"Patient\" DROP COLUMN \"note\"\n\
        \x20     What it does: Drops column \"Patient\".\"note\", destroying its data.\n\
        \x20     Instead: Contract step. Ship the release that stops writing this column, let it run, then drop the column in the next release.\n\
         \n\
        \x20   Table dropped  (drop-table)\n\
        \x20     packages/database/prisma/migrations/20260201000000_step/migration.sql:5\n\
        \x20     DROP TABLE \"Legacy\"\n\
        \x20     What it does: Drops table \"Legacy\", destroying every row in it.\n\
        \x20     Instead: Ship the release that stops reading this table first. Drop it in a later, separate migration, once no running version references it.\n\
         \n\
         2 finding(s) across 1 migration(s); 2 expand-only."
    );
    assert_eq!(
        review(&[BASELINE]).describe(folder),
        "Migration safety: 1 migration(s), all expand-only.\n\
         No statement in this history destroys data or breaks a running older version."
    );
}

#[test]
fn a_workflow_shows_each_finding_on_its_own_line_of_the_change() {
    let folder = Path::new("packages/database/prisma/migrations");
    let sql = "\nALTER TABLE \"Patient\" ALTER COLUMN \"note\" TYPE CHAR(2) USING replace(\"note\", '%0A', '');\nDROP TABLE \"Legacy\";";
    let annotations = review(&[BASELINE, sql]).annotations(folder);
    // A percent sign in the statement stays one, and does not become the start of an escape.
    assert_eq!(
        annotations,
        "::warning file=packages/database/prisma/migrations/20260201000000_step/migration.sql,line=2,title=Column type narrowed::\
         Changes \"Patient\".\"note\" from TEXT to CHAR(2), which is not a widening. Values that do not fit are lost or abort the migration, and the whole table is rewritten under a lock.\
         %0A%0AInstead: Add a new column of the new type, backfill it, switch the code over, then drop the old column in a later release.\
         %0A%0AALTER TABLE \"Patient\" ALTER COLUMN \"note\" TYPE CHAR(2) USING replace(\"note\", '%250A', '')\n\
         ::warning file=packages/database/prisma/migrations/20260201000000_step/migration.sql,line=3,title=Table dropped::\
         Drops table \"Legacy\", destroying every row in it.\
         %0A%0AInstead: Ship the release that stops reading this table first. Drop it in a later, separate migration, once no running version references it.\
         %0A%0ADROP TABLE \"Legacy\""
    );
    assert_eq!(review(&[BASELINE]).annotations(folder), "");
}

#[test]
fn every_rule_says_what_breaks_and_names_the_safe_way() {
    let cases = [
        (
            r#"ALTER TABLE "Patient" ADD COLUMN "ssn" TEXT NOT NULL;"#,
            "NOT NULL without a default  (not-null-without-default)",
            "Adds NOT NULL column \"Patient\".\"ssn\" with no default. On a table that already has rows this fails outright, and the deploy stops halfway.",
            "Add the column nullable, backfill it, and add the NOT NULL constraint in a later release - or give this column a DEFAULT so existing rows have a value.",
        ),
        (
            r#"ALTER TABLE "Patient" ALTER COLUMN "note" SET NOT NULL;"#,
            "NOT NULL without a default  (not-null-without-default)",
            "Makes existing column \"Patient\".\"note\" NOT NULL, and it has no default. Any row holding NULL fails the constraint and the deploy stops halfway.",
            "Backfill the column and set a DEFAULT in one release; add NOT NULL in the next, once no row can be NULL.",
        ),
        (
            r#"ALTER TABLE "Patient" ALTER COLUMN "note" TYPE DATE;"#,
            "Column type narrowed  (type-narrowing)",
            "Changes \"Patient\".\"note\" from TEXT to DATE, which is not a widening. Values that do not fit are lost or abort the migration, and the whole table is rewritten under a lock.",
            "Add a new column of the new type, backfill it, switch the code over, then drop the old column in a later release.",
        ),
        (
            r#"ALTER TABLE "Patient" RENAME TO "Person";"#,
            "Renamed in place  (rename)",
            "Renames part of \"Patient\". The old name disappears the instant this runs, so any version still running breaks immediately.",
            "Add the new name, write to both, migrate readers, then remove the old one in a later release.",
        ),
    ];
    for (sql, title, message, remedy) in cases {
        let finding = &found_in_last(&[BASELINE, sql])[0];
        assert_eq!(finding.message, message);
        assert_eq!(finding.remedy, remedy);
        let report = review(&[BASELINE, sql]).describe(Path::new("x"));
        assert!(report.contains(&format!("\n    {title}\n")), "{report}");
    }
}

#[test]
fn a_long_statement_is_cut_short_in_the_report() {
    let rename = |added: usize| {
        let long = "X".repeat(added);
        let sql = format!("ALTER TABLE \"Legacy\" {long}, RENAME TO \"B\";");
        found_in_last(&[BASELINE, &sql])[0].statement.clone()
    };
    let shortest = rename(0).len();
    assert_eq!(rename(160 - shortest).len(), 160);
    assert!(rename(160 - shortest).ends_with("RENAME TO \"B\""));
    let cut = rename(161 - shortest);
    assert_eq!(cut.len(), 160);
    assert!(cut.starts_with("ALTER TABLE \"Legacy\" XXX") && cut.ends_with("..."));
}

#[test]
fn a_file_built_to_be_slow_is_read_in_a_moment() {
    let run = 50_000;
    let slow = [
        format!(
            "ALTER TABLE \"A\" ADD COLUMN \"note\"{}TEXT NOT NULL;",
            " ".repeat(run)
        ),
        format!(
            "CREATE TABLE \"A\" (\"note\" TEXT{}NOT NULL);",
            " ".repeat(run)
        ),
        format!(
            "ALTER TABLE \"A\" ALTER COLUMN \"a\" TYPE TIMESTAMP{}WITH TIME ZONE;",
            "\t".repeat(run)
        ),
        "/*".repeat(run),
        "$".repeat(run),
        "$a".repeat(run),
        "'".repeat(run + 1),
        "(".repeat(run),
        format!("CREATE TABLE \"A\" ({});", "\"a\" INT,".repeat(run)),
        format!("ALTER TABLE \"A\" {};", "DROP \"a\", ".repeat(run)),
    ];
    for sql in slow {
        let started = Instant::now();
        review(&[&sql]);
        // The point is the difference between a moment and minutes, on a busy computer too.
        let start: String = sql.chars().take(40).collect();
        assert!(started.elapsed() < Duration::from_secs(5), "{start}");
    }
}

#[test]
fn a_folder_is_read_in_the_order_its_migrations_are_applied_in() {
    let folder = Folder::new();
    for name in ["20260301000000_c", "20260101000000_a", "20260201000000_b"] {
        folder.write(
            &format!("{name}/migration.sql"),
            format!("SELECT '{name}';"),
        );
    }
    // Neither of these is a migration, and neither stops the review.
    folder.write("migration_lock.toml", "provider = \"postgresql\"");
    fs::create_dir(folder.path().join("stray")).unwrap();

    let migrations = read(folder.path()).unwrap();
    let names: Vec<&str> = migrations
        .iter()
        .map(|migration| migration.name.as_str())
        .collect();
    assert_eq!(
        names,
        ["20260101000000_a", "20260201000000_b", "20260301000000_c"]
    );
    assert_eq!(migrations[0].sql, "SELECT '20260101000000_a';");
}

#[test]
fn a_folder_that_cannot_be_read_is_an_error_and_not_an_empty_history() {
    let folder = Folder::new();
    let missing = folder.path().join("missing");
    let Err(Error::File(path, _)) = read(&missing) else {
        panic!("a missing folder was read");
    };
    assert_eq!(path, missing);

    // A folder where the file should be: there is something, and it cannot be read.
    fs::create_dir_all(folder.path().join("20260101000000_a/migration.sql")).unwrap();
    let error = read(folder.path()).unwrap_err().to_string();
    assert!(
        error.contains("20260101000000_a/migration.sql: "),
        "{error}"
    );
}

#[test]
fn the_history_of_this_repository_only_adds_since_its_first_release() {
    let folder =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/database/prisma/migrations");
    let report = lint(&read(&folder).unwrap());
    assert!(report.0.len() >= 24);
    let destructive: Vec<_> = report
        .0
        .iter()
        .filter(|migration| !migration.findings.is_empty())
        .collect();
    // This one rebuilt the audit trail before anybody had a database, and it refuses to run on one
    // that has entries. Nobody will apply it again.
    let [first] = destructive[..] else {
        panic!("{}", report.describe(&folder));
    };
    assert_eq!(first.name, "20260813000000_emr_data_model");
    let found: Vec<_> = first
        .findings
        .iter()
        .map(|finding| (finding.rule, finding.line))
        .collect();
    let mut expected = vec![(Rule::NotNullWithoutDefault, 202); 6];
    expected.insert(5, (Rule::DropColumn, 202));
    assert_eq!(found, expected);
}

/// An installation whose third migration drops a column on its third line.
fn installation() -> Installation {
    let installation = Installation::new("");
    let migrations = [
        ("20260101000000_init", BASELINE),
        (
            "20260102000000_add",
            "ALTER TABLE \"Patient\" ADD COLUMN \"a\" TEXT;",
        ),
        (
            "20260103000000_drop",
            "-- Nobody needs it.\n\nALTER TABLE \"Patient\" DROP COLUMN \"a\";",
        ),
    ];
    for (name, sql) in migrations {
        let path = format!("packages/database/prisma/migrations/{name}/migration.sql");
        installation.folder.write(&path, sql);
    }
    installation
}

#[test]
fn the_command_reports_and_only_refuses_when_it_is_told_to() {
    let installation = installation();
    let folder = "packages/database/prisma/migrations";
    let report = |path: &Path, shown: &Path| {
        let report = lint(&read(path).unwrap());
        (
            report.describe(shown) + "\n",
            report.annotations(shown) + "\n",
        )
    };
    let path = installation.folder.path().join(folder);
    let (described, annotated) = report(&path, Path::new(folder));
    assert!(described.contains("20260103000000_drop"), "{described}");

    assert_eq!(
        installation.run(&["lint-migrations"]).succeeded(),
        described
    );
    let said = installation
        .run(&["lint-migrations", "--annotate"])
        .succeeded();
    assert_eq!(said, format!("{annotated}{described}"));
    let said = installation.run(&["lint-migrations", "--strict"]).refused();
    assert_eq!(said, described);

    // Another folder is named as it was typed, or from the installation when it is in there.
    let from = "packages/database";
    let said = installation.folder.run_from(
        from,
        "bin/openrunic-ops",
        &[
            "lint-migrations",
            "--dir",
            "../database/./prisma/migrations",
        ],
    );
    assert_eq!(said.succeeded(), described);
    let elsewhere = Folder::new();
    elsewhere.write("20260101000000_init/migration.sql", BASELINE);
    let (described, _) = report(elsewhere.path(), elsewhere.path());
    let arguments = [
        "lint-migrations",
        "--strict",
        "--annotate",
        "--dir",
        elsewhere.path().to_str().unwrap(),
    ];
    assert_eq!(installation.run(&arguments).succeeded(), described);

    // Without a name after it, the flag means the folder it was typed in.
    let said = installation.run(&["lint-migrations", "--dir"]).succeeded();
    assert_eq!(
        said,
        report(&installation.folder.path().join("bin"), Path::new("~")).0
    );
}
