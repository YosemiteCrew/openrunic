//! The walls between practices, and what the application may do inside its own.
//!
//! Most of this is asked in plain SQL, because the point is what the database itself refuses when
//! everything in front of it has gone wrong.

use std::time::{Duration, Instant};

use openrunic_database::testing::{self, APPLICATION, OWNER, practice};
use openrunic_database::{
    Database, Filter,
    tables::{practice::Organisation, registration::Patient},
};
use serde_json::json;
use tokio_postgres::{Client, error::SqlState};
use uuid::Uuid;

use crate::support::{Opened, ask, ask_within, connect, connect_to};

/// Every patient the connection can see, which other tests add to all the time.
const PATIENTS: &str = r#"SELECT "id" FROM "Patient""#;

/// Two practices with a patient each, and a connection that belongs to neither.
async fn two(role: &str) -> (Client, Opened, Opened) {
    (
        connect(role).await,
        Opened::new().await,
        Opened::new().await,
    )
}

fn code(answer: Result<Vec<String>, tokio_postgres::Error>) -> SqlState {
    answer.unwrap_err().code().unwrap().clone()
}

/// Which of the privileges on a table the application holds.
async fn privileges(table: &str) -> Vec<&'static str> {
    let client = connect(APPLICATION).await;
    let mut held = Vec::new();
    for privilege in ["SELECT", "INSERT", "UPDATE", "DELETE", "TRUNCATE"] {
        let sql = format!("SELECT has_table_privilege('\"{table}\"', '{privilege}')");
        if ask(&client, &sql).await.unwrap() == [Some("t".to_owned())] {
            held.push(privilege);
        }
    }
    held
}

#[tokio::test]
async fn neither_role_can_step_over_a_policy() {
    // Either attribute would make every policy decorative, and every test here pass regardless.
    for role in [APPLICATION, OWNER] {
        let client = connect(role).await;
        let sql = "SELECT current_user || rolsuper || rolbypassrls FROM pg_roles
            WHERE rolname = current_user";
        let expected = Some(format!("{role}falsefalse"));
        assert_eq!(ask(&client, sql).await.unwrap(), [expected]);
    }
}

#[tokio::test]
async fn the_application_owns_no_table_so_it_cannot_turn_a_policy_off() {
    let client = connect(APPLICATION).await;
    let sql = "SELECT relname FROM pg_class WHERE relnamespace = 'public'::regnamespace
        AND relkind = 'r' AND pg_get_userbyid(relowner) = current_user";
    assert!(ask(&client, sql).await.unwrap().is_empty());
    let refused = client.batch_execute(r#"ALTER TABLE "Patient" NO FORCE ROW LEVEL SECURITY"#);
    let refused = refused.await.unwrap_err();
    assert_eq!(refused.code(), Some(&SqlState::INSUFFICIENT_PRIVILEGE));
}

#[tokio::test]
async fn the_application_may_change_rows_and_never_empty_a_table() {
    // A policy does not apply to TRUNCATE, so whoever may do that can empty every practice.
    let rows = ["SELECT", "INSERT", "UPDATE", "DELETE"];
    assert_eq!(privileges("Patient").await, rows);
}

#[tokio::test]
async fn what_is_only_added_to_cannot_be_rewritten() {
    for ledger in [
        "AuditEvent",
        "StockMovement",
        "StockLotStatusChange",
        "PrescriptionFill",
    ] {
        assert_eq!(privileges(ledger).await, ["SELECT", "INSERT"], "{ledger}");
    }
}

#[tokio::test]
async fn the_application_cannot_reach_the_record_of_migrations() {
    // The one table without a policy, so this is all that protects it.
    assert!(privileges("_prisma_migrations").await.is_empty());
}

#[tokio::test]
async fn every_table_but_the_record_of_migrations_has_a_policy_that_binds_its_owner_too() {
    let owner = connect(OWNER).await;
    // Asked this way round, a table that a later migration adds without a policy fails here.
    let open = "SELECT relname FROM pg_class WHERE relnamespace = 'public'::regnamespace
        AND relkind = 'r' AND NOT (relrowsecurity AND relforcerowsecurity)";
    let expected = [Some("_prisma_migrations".to_owned())];
    assert_eq!(ask(&owner, open).await.unwrap(), expected);
}

#[tokio::test]
async fn every_policy_is_for_reading_and_for_writing() {
    let owner = connect(OWNER).await;
    // `ALL` is what keeps one of the four verbs from being forgotten. `qual` is about the rows that
    // are there, and `with_check` about the ones a write would make.
    let sql = r#"SELECT count(*) = count(DISTINCT tablename)
            AND count(*) = (SELECT count(*) - 1 FROM pg_class
                WHERE relnamespace = 'public'::regnamespace AND relkind = 'r')
            AND bool_and(policyname = 'tenant_isolation' AND cmd = 'ALL' AND roles = '{public}')
            AND bool_and(qual IS NOT NULL AND with_check = qual)
            AND bool_and(starts_with(qual,
                CASE tablename WHEN 'Organisation' THEN '(id = ' ELSE '("tenantId" = ' END))
            AND bool_and(qual LIKE '%current_setting(''openrunic.tenant_id''::text, true)%')
        FROM pg_policies WHERE schemaname = 'public'"#;
    assert_eq!(ask(&owner, sql).await.unwrap(), [Some("t".to_owned())]);
}

#[tokio::test]
async fn a_practice_sees_its_own_patients_and_nobody_elses() {
    for role in [APPLICATION, OWNER] {
        let (client, a, b) = two(role).await;
        for (one, other) in [(&a, &b), (&b, &a)] {
            let seen = ask_within(&client, one.id, PATIENTS).await.unwrap();
            assert_eq!(seen, [one.patient.id.to_string()], "{role}");
            // Knowing the identifier does not help.
            let sql = format!("{PATIENTS} WHERE \"id\" = '{}'", other.patient.id);
            assert!(
                ask_within(&client, one.id, &sql).await.unwrap().is_empty(),
                "{role}"
            );
        }
        let organisations = ask_within(&client, a.id, r#"SELECT "id" FROM "Organisation""#).await;
        assert_eq!(organisations.unwrap(), [a.id.to_string()], "{role}");
    }
}

#[tokio::test]
async fn only_the_owner_is_told_how_many_practices_there_are() {
    let address = testing::empty().await.unwrap();
    let owner = Database::at(&address).unwrap();
    owner.migrate(APPLICATION).await.unwrap();
    assert_eq!(owner.practices().await.unwrap(), 0);
    let ids = [
        practice(&owner).await.unwrap(),
        practice(&owner).await.unwrap(),
    ];
    assert_eq!(owner.practices().await.unwrap(), 2);

    // The policies hold the owner again as soon as that has been answered, on this connection too.
    for id in ids {
        let own = owner.practice(id).await.unwrap();
        let count = own.count::<Organisation>(&Filter::default()).await;
        assert_eq!(count.unwrap(), 1);
    }
    let client = connect_to(&address).await;
    let count = ask(&client, r#"SELECT count(*) FROM "Organisation""#).await;
    assert_eq!(count.unwrap(), [Some("0".to_owned())]);

    let application = Database::at(&address.replace(OWNER, APPLICATION)).unwrap();
    let refused = application.practices().await.unwrap_err().to_string();
    let expected = "the database refused: must be owner of table Organisation (42501)";
    assert_eq!(refused, expected);
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn counting_the_practices_never_holds_up_the_application_for_long() {
    let address = testing::empty().await.unwrap();
    let owner = Database::at(&address).unwrap();
    owner.migrate(APPLICATION).await.unwrap();
    // Such as a backup, which keeps every table as it is until it is done.
    let client = connect_to(&address).await;
    let hold = r#"BEGIN; LOCK TABLE "Organisation" IN ACCESS SHARE MODE"#;
    client.batch_execute(hold).await.unwrap();
    let started = Instant::now();
    let refused = owner.practices().await.unwrap_err().to_string();
    let expected = "the database refused: canceling statement due to statement timeout (57014)";
    assert_eq!(refused, expected);
    // Everybody who needs the table waits behind this. It gives up after five seconds, and a machine
    // that is busy can take a few more to say so.
    assert!(started.elapsed() < Duration::from_secs(20));

    // Without the owner in the address this is a superuser, whom no policy binds. That one does not
    // have to wait for anybody.
    let (superuser, _) = address.split_once("&options").unwrap();
    let superuser = Database::at(superuser).unwrap();
    assert_eq!(superuser.practices().await.unwrap(), 0);
    testing::discard(&address).await.unwrap();
}

#[tokio::test]
async fn a_practice_cannot_change_or_delete_what_belongs_to_another() {
    for role in [APPLICATION, OWNER] {
        let (client, a, b) = two(role).await;
        for sql in [
            r#"UPDATE "Patient" SET "familyName" = 'Rewritten' WHERE "id" ="#,
            r#"DELETE FROM "Patient" WHERE "id" ="#,
        ] {
            let sql = format!("{sql} '{}' RETURNING \"id\"", b.patient.id);
            assert!(
                ask_within(&client, a.id, &sql).await.unwrap().is_empty(),
                "{role}"
            );
        }
        let still = r#"SELECT "familyName" FROM "Patient""#;
        assert_eq!(
            ask_within(&client, b.id, still).await.unwrap(),
            ["Patientsson"],
            "{role}"
        );
    }
}

#[tokio::test]
async fn a_practice_cannot_add_a_row_to_another_or_hand_one_over() {
    let (client, a, b) = two(APPLICATION).await;
    let add = |practice: Uuid| {
        format!(
            r#"INSERT INTO "Patient"
                ("id", "tenantId", "mrn", "givenName", "familyName", "birthDate", "updatedAt")
            VALUES (gen_random_uuid(), '{practice}', 'OR-900001', 'Testina', 'Patientsson',
                DATE '1994-03-02', now()) RETURNING "id""#
        )
    };
    let refused = ask_within(&client, a.id, &add(b.id)).await;
    assert_eq!(code(refused), SqlState::INSUFFICIENT_PRIVILEGE);
    // The same row with its own practice on it. Otherwise the above could mean that nothing works.
    assert_eq!(
        ask_within(&client, a.id, &add(a.id)).await.unwrap().len(),
        1
    );

    let hand_over = format!("UPDATE \"Patient\" SET \"tenantId\" = '{}'", b.id);
    let refused = ask_within(&client, a.id, &hand_over).await;
    assert_eq!(code(refused), SqlState::INSUFFICIENT_PRIVILEGE);
}

#[tokio::test]
async fn whoever_does_not_say_which_practice_reads_and_writes_nothing() {
    for role in [APPLICATION, OWNER] {
        let (client, a, _) = two(role).await;
        for sql in [
            PATIENTS,
            r#"SELECT "id" FROM "Organisation""#,
            r#"UPDATE "Patient" SET "familyName" = 'Rewritten' RETURNING "id""#,
            r#"DELETE FROM "Patient" RETURNING "id""#,
        ] {
            assert!(ask(&client, sql).await.unwrap().is_empty(), "{role}: {sql}");
        }
        let still = r#"SELECT "familyName" FROM "Patient""#;
        assert_eq!(
            ask_within(&client, a.id, still).await.unwrap(),
            ["Patientsson"],
            "{role}"
        );
        // Nor does saying one that does not exist.
        assert!(
            ask_within(&client, Uuid::now_v7(), PATIENTS)
                .await
                .unwrap()
                .is_empty()
        );
    }
}

#[tokio::test]
async fn a_connection_forgets_the_practice_when_the_transaction_ends() {
    let (client, a, _) = two(APPLICATION).await;
    assert_eq!(ask_within(&client, a.id, PATIENTS).await.unwrap().len(), 1);
    // What is left is an empty text and not the absence of one. A policy that did not allow for
    // that would fail here instead of showing nothing.
    let setting = "SELECT current_setting('openrunic.tenant_id', true)";
    assert_eq!(ask(&client, setting).await.unwrap(), [Some(String::new())]);
    assert!(ask(&client, PATIENTS).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_setting_for_the_whole_session_would_not_be_forgotten() {
    // This is the mistake that `LOCAL` avoids, shown rather than asserted to be absent: the next
    // person to be given this connection would see the practice of the one before.
    let (client, a, _) = two(APPLICATION).await;
    let set = format!("SET openrunic.tenant_id = '{}'", a.id);
    client.batch_execute(&set).await.unwrap();
    assert_eq!(ask(&client, PATIENTS).await.unwrap().len(), 1);
    client
        .batch_execute("SET openrunic.tenant_id = ''")
        .await
        .unwrap();
    assert!(ask(&client, PATIENTS).await.unwrap().is_empty());
}

#[tokio::test]
async fn an_opened_practice_cannot_reach_another_either() {
    let (_, a, b) = two(APPLICATION).await;
    let (open, everyone) = (a.open().await, Filter::default());
    let seen: Vec<Patient> = open.list(&everyone, &[], 0..10).await.unwrap();
    assert_eq!(seen, [a.patient]);

    let theirs = Filter::default().is("id", b.patient.id);
    assert_eq!(open.find::<Patient>(&theirs).await.unwrap(), None);
    let change = json!({ "familyName": "Rewritten" });
    let changed: Vec<Patient> = open.update(&theirs, &change).await.unwrap();
    assert!(changed.is_empty());
}

/// The administrator, whom no policy holds, stands in for one that was forgotten.
#[tokio::test]
async fn an_opened_practice_keeps_to_itself_even_without_a_policy() {
    let (_, a, b) = two(APPLICATION).await;
    let administrator = testing::address("none").await.unwrap();
    let open = Database::at(&administrator).unwrap();
    let open = open.practice(a.id).await.unwrap();
    let everyone = Filter::default;
    let seen: Vec<Patient> = open.list(&everyone(), &[], 0..10).await.unwrap();
    assert_eq!(seen, [a.patient]);
    assert_eq!(open.count::<Patient>(&everyone()).await.unwrap(), 1);
    let either = everyone().either([everyone(), everyone().is("id", b.patient.id)]);
    assert_eq!(open.count::<Patient>(&either).await.unwrap(), 1);
    let theirs = everyone().is("tenantId", b.id);
    assert_eq!(open.count::<Patient>(&theirs).await.unwrap(), 0);
    assert_eq!(open.count::<Organisation>(&everyone()).await.unwrap(), 1);

    let move_away = json!({ "mrn": "OR-2", "tenantId": b.id });
    let changed: Vec<Patient> = open.update(&everyone(), &move_away).await.unwrap();
    assert_eq!(changed.len(), 1);
    assert_eq!(
        (changed[0].tenant_id, changed[0].mrn.as_str()),
        (a.id, "OR-2")
    );
}

/// The bounds on emergency access are kept by the database, because only it can keep them when the
/// same chart is asked for twice at the same moment.
mod in_an_emergency {
    use super::*;

    async fn readers(client: &Client, practice: Uuid) -> [String; 2] {
        let sql = |name: &str| {
            format!(
                r#"INSERT INTO "User" ("id", "tenantId", "email", "givenName", "familyName", "updatedAt")
                VALUES (gen_random_uuid(), '{practice}', '{name}@clinic.invalid', 'Testy', 'Readerson',
                    now()) RETURNING "id""#
            )
        };
        let one = ask_within(client, practice, &sql("one"))
            .await
            .unwrap()
            .remove(0);
        [
            one,
            ask_within(client, practice, &sql("two"))
                .await
                .unwrap()
                .remove(0),
        ]
    }

    async fn second_patient(client: &Client, practice: Uuid) -> String {
        let sql = format!(
            r#"INSERT INTO "Patient"
                ("id", "tenantId", "mrn", "givenName", "familyName", "birthDate", "updatedAt")
            VALUES (gen_random_uuid(), '{practice}', 'OR-100483', 'Testolina', 'Patientsson',
                DATE '1988-11-19', now()) RETURNING "id""#
        );
        ask_within(client, practice, &sql).await.unwrap().remove(0)
    }

    /// Declares an emergency that started so many hours ago and lasts for one.
    async fn declare(
        client: &Client,
        practice: Uuid,
        [reader, patient]: [&str; 2],
        hours_ago: u32,
    ) -> Result<Vec<String>, tokio_postgres::Error> {
        let sql = format!(
            r#"INSERT INTO "BreakGlassGrant" ("id", "tenantId", "userId", "patientId", "reason",
                "grantedAt", "expiresAt", "updatedAt")
            VALUES (gen_random_uuid(), '{practice}', '{reader}', '{patient}', 'Collapsed in reception.',
                now() - interval '{hours_ago} hours', now() - interval '{hours_ago} hours' + interval '1 hour',
                now()) RETURNING "id""#
        );
        ask_within(client, practice, &sql).await
    }

    #[tokio::test]
    async fn a_chart_is_declared_once_at_a_time_by_each_reader() {
        let (client, a, _) = two(APPLICATION).await;
        let [one, two] = readers(&client, a.id).await;
        let chart = a.patient.id.to_string();
        let other_chart = second_patient(&client, a.id).await;

        assert_eq!(
            declare(&client, a.id, [&one, &chart], 0)
                .await
                .unwrap()
                .len(),
            1
        );
        let again = declare(&client, a.id, [&one, &chart], 0).await;
        assert_eq!(code(again), SqlState::UNIQUE_VIOLATION);
        // Two clinicians at one emergency is what this is for, and so is one with a bad afternoon.
        assert_eq!(
            declare(&client, a.id, [&two, &chart], 0)
                .await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            declare(&client, a.id, [&one, &other_chart], 0)
                .await
                .unwrap()
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn one_of_two_declarations_at_the_same_moment_is_refused() {
        let (client, a, _) = two(APPLICATION).await;
        let another = connect(APPLICATION).await;
        let [reader, _] = readers(&client, a.id).await;
        let chart = a.patient.id.to_string();
        let same = [reader.as_str(), chart.as_str()];
        let (first, second) = tokio::join!(
            declare(&client, a.id, same, 0),
            declare(&another, a.id, same, 0)
        );
        let (kept, refused) = if first.is_ok() {
            (first, second)
        } else {
            (second, first)
        };
        assert_eq!(kept.unwrap().len(), 1);
        assert_eq!(code(refused), SqlState::UNIQUE_VIOLATION);
        let all = r#"SELECT "id" FROM "BreakGlassGrant""#;
        assert_eq!(ask_within(&client, a.id, all).await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_chart_can_be_declared_again_when_the_hour_is_over() {
        let (client, a, _) = two(APPLICATION).await;
        let [reader, _] = readers(&client, a.id).await;
        let chart = a.patient.id.to_string();
        assert_eq!(
            declare(&client, a.id, [&reader, &chart], 2)
                .await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            declare(&client, a.id, [&reader, &chart], 0)
                .await
                .unwrap()
                .len(),
            1
        );
    }
}

#[tokio::test]
async fn two_practices_with_the_same_record_number_do_not_meet() {
    let opened = Opened::new().await;
    let another = practice(&opened.database).await.unwrap();
    let open = opened.database.practice(another).await.unwrap();
    let theirs = crate::support::new_patient(&opened.patient.mrn);
    assert_eq!(
        open.insert::<Patient>(&theirs).await.unwrap().mrn,
        opened.patient.mrn
    );
}
