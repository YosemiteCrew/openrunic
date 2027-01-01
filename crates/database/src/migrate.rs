//! Bringing the tables up to date.

use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{Database, Error, hex};

macro_rules! migration {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!("../migrations/", $name, "/migration.sql")),
        )
    };
}

/// Every change to the tables, in the order they are made.
///
/// One that has been released is never edited, because the databases that already have it will not
/// run it again. The next change is a new file and a new line here.
pub(crate) const MIGRATIONS: &[(&str, &str)] = &[
    migration!("0000000000000_init"),
    migration!("20260813000000_emr_data_model"),
    migration!("20260813120000_row_level_security"),
    migration!("20260815000000_referrals"),
    migration!("20260817000000_inventory"),
    migration!("20260821000000_collections_workflow"),
    migration!("20260821010000_document_triage"),
    migration!("20260821020000_telehealth"),
    migration!("20260821030000_value_sets"),
    migration!("20260821040000_imaging_studies"),
    migration!("20260823120000_lot_status_history"),
    migration!("20260823140000_stock_posting_status_change"),
    migration!("20260903000000_procedures"),
    migration!("20260903010000_care_teams"),
    migration!("20260903020000_care_plans"),
    migration!("20260903030000_goals"),
    migration!("20260903040000_care_team_patient_and_restrict"),
    migration!("20260903050000_devices"),
    migration!("20260903060000_break_glass_grants"),
    migration!("20260903070000_break_glass_ceiling"),
    migration!("20260903080000_task_assigned_by"),
    migration!("20260905120000_break_glass_repeat_dedupe"),
    migration!("20260912120000_prescription_fills"),
    migration!("20260918000000_message_patient_compartment"),
    migration!("20261227120000_fill_in_old_rows"),
    migration!("20261229220000_statement_asked"),
    migration!("20261230140000_allocation_reversals"),
    migration!("20270101100000_review_note"),
];

/// The number of the lock that a migration holds, so that two never run at once. It is the one
/// earlier releases take, so theirs and these keep out of each other's way too.
const LOCK: i64 = 72_707_369;

/// The record of what has been applied. It has the name and the columns that earlier releases gave
/// it, so a database can go from them to this one and back.
const LEDGER: &str = r#"CREATE TABLE IF NOT EXISTS "_prisma_migrations" (
    "id" VARCHAR(36) PRIMARY KEY NOT NULL,
    "checksum" VARCHAR(64) NOT NULL,
    "finished_at" TIMESTAMPTZ,
    "migration_name" VARCHAR(255) NOT NULL,
    "logs" TEXT,
    "rolled_back_at" TIMESTAMPTZ,
    "started_at" TIMESTAMPTZ NOT NULL DEFAULT now(),
    "applied_steps_count" INTEGER NOT NULL DEFAULT 0
)"#;

/// Stops when there are tables here and no record of any migration. Then this is the database of
/// something else, and what comes next would let the application read and change all that is in it.
const STRANGERS: &str = r#"DO $$ BEGIN
    IF to_regclass('"_prisma_migrations"') IS NULL
        AND EXISTS (SELECT FROM pg_tables WHERE schemaname = 'public')
    THEN
        RAISE EXCEPTION 'it has tables, and no record that openrunic made them; openrunic needs a database of its own';
    END IF;
END $$"#;

/// The tables that are only ever added to.
const LEDGERS: [&str; 4] = [
    "AuditEvent",
    "PrescriptionFill",
    "StockLotStatusChange",
    "StockMovement",
];

/// What a run of the migrations did.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Migrated {
    /// The migrations that were applied, in this order.
    pub added: Vec<&'static str>,
    /// The role the application connects as.
    pub role: String,
    /// Whether that role is there. When it is not, somebody still has to make it and then do this
    /// again.
    pub has_role: bool,
}

impl Database {
    /// Applies every migration this database does not have yet, and gives the role the application
    /// connects as what it needs: to read and to change rows, and for a ledger only to add to it.
    ///
    /// This is for the owner of the tables, which that role must never be. The address can name
    /// another role with the option `openrunic.app_role`.
    ///
    /// Each migration is applied and written down in a single transaction, so one that fails leaves
    /// nothing behind and can be tried again.
    ///
    /// # Errors
    ///
    /// The migration that failed, and why. An earlier release could leave one half done, or somebody
    /// applied one with another content than it has here, and then nothing is applied until somebody
    /// has looked at it. The database of another program is left as it is. A role that the walls
    /// between practices would not hold is refused as well, and so is one that could empty a table or
    /// change a ledger through a right that this cannot take away from it. So is a database in which the
    /// policy of a table is switched off.
    pub async fn migrate(&self, role: &str) -> Result<Migrated, Error> {
        self.prepare(MIGRATIONS, role).await
    }

    /// Gives the role its rights as [`migrate`](Self::migrate) does, and applies nothing.
    ///
    /// A backup says nothing about any role, so a database that was made from one needs this. It can
    /// be the backup of an earlier release, for somebody who is going back to that.
    ///
    /// # Errors
    ///
    /// Those of [`migrate`](Self::migrate), but for a migration that fails.
    pub async fn grant(&self, role: &str) -> Result<Migrated, Error> {
        self.prepare(&[], role).await
    }

    /// Applies those of these migrations that the database does not have, and gives the role its rights.
    async fn prepare(
        &self,
        migrations: &[(&'static str, &str)],
        role: &str,
    ) -> Result<Migrated, Error> {
        // The lock belongs to the connection, so it is let go of by closing it.
        let owner = deadpool_postgres::Object::take(self.pool.get().await?);
        let lock = format!(
            "SET search_path = public;
            SET lock_timeout = '60s'; SELECT pg_advisory_lock({LOCK}); RESET lock_timeout;
            {STRANGERS}; {LEDGER}"
        );
        owner.batch_execute(&lock).await?;
        // The migration that brought in the policies reads the name from here, too.
        let name = "SELECT set_config('openrunic.app_role',
            coalesce(nullif(current_setting('openrunic.app_role', true), ''), $1), false)";
        let role = owner.query_one(name, &[&role]).await?.try_get(0)?;

        let ledger = r#"SELECT "migration_name", "checksum", "finished_at" IS NOT NULL
            FROM "_prisma_migrations" WHERE "rolled_back_at" IS NULL ORDER BY "migration_name""#;
        let mut applied = Vec::new();
        for row in owner.query(ledger, &[]).await? {
            let (name, checksum): (String, String) = (row.try_get(0)?, row.try_get(1)?);
            let ours = MIGRATIONS.iter().find(|(ours, _)| *ours == name);
            let problem = if !row.try_get::<_, bool>(2)? {
                "was started by an earlier release and did not finish"
            } else if ours.is_some_and(|(_, script)| checksum_of(script) != checksum) {
                "was applied here with another content than this release has"
            } else {
                applied.push(name);
                continue;
            };
            return Err(Error::Migration(name, problem.to_owned()));
        }

        let mut added = Vec::new();
        for (name, script) in migrations {
            if applied.iter().any(|applied| applied == name) {
                continue;
            }
            let (id, checksum) = (Uuid::now_v7(), checksum_of(script));
            // Neither a name nor a checksum has anything in it that needs quoting.
            let apply = format!(
                r#"BEGIN; {script}
                ; INSERT INTO "_prisma_migrations"
                    ("id", "checksum", "migration_name", "finished_at", "applied_steps_count")
                VALUES ('{id}', '{checksum}', '{name}', clock_timestamp(), 1); COMMIT"#
            );
            if let Err(error) = owner.batch_execute(&apply).await {
                let problem = Error::from(error).to_string();
                return Err(Error::Migration((*name).to_owned(), problem));
            }
            added.push(*name);
        }

        owner.batch_execute(&rights()).await?;
        let has_role = "SELECT EXISTS (SELECT FROM pg_roles
            WHERE rolname = current_setting('openrunic.app_role'))";
        let has_role = owner.query_one(has_role, &[]).await?.try_get(0)?;
        Ok(Migrated {
            added,
            role,
            has_role,
        })
    }
}

/// What the record has about the content of a migration. Earlier releases write down the same.
fn checksum_of(script: &str) -> String {
    hex(&Sha256::digest(script))
}

/// Makes sure that every policy is on, and gives the role of the application its rights, if it is there.
///
/// One that was made after the tables has none yet. Afterwards only what may never be allowed is
/// taken away again, so whoever runs this can be stricter than we are. What the role may do because
/// everybody may, or because it belongs to another one, cannot be taken away from it here. So where
/// that is too much, it is refused, whether or not it would have to ask for it with `SET ROLE` first.
fn rights() -> String {
    let ledgers = LEDGERS.map(|ledger| format!("'{ledger}'")).join(", ");
    format!(
        r#"DO $$
        DECLARE
            application name := current_setting('openrunic.app_role');
            -- The tables with the rows of the practices. An extension can have others here.
            ours regclass[] := ARRAY(
                SELECT oid::regclass FROM pg_class own
                WHERE relnamespace = 'public'::regnamespace AND relkind = 'r'
                    AND (relname = 'Organisation' OR EXISTS (
                        SELECT FROM pg_attribute WHERE attrelid = own.oid AND attname = 'tenantId'
                    ))
            );
            -- Those that are only ever added to. The backup of an earlier release does not have all of them.
            ledgers regclass[] := ARRAY(
                SELECT oid::regclass FROM pg_class WHERE oid = ANY (ours) AND relname IN ({ledgers})
            );
            seen text;
        BEGIN
            SELECT oid::regclass INTO seen FROM pg_class
                WHERE oid = ANY (ours) AND NOT (relrowsecurity AND relforcerowsecurity);
            IF FOUND THEN
                RAISE EXCEPTION 'the policy of % is switched off; ALTER TABLE % ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY switches it on again', seen, seen;
            END IF;
            IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = application) THEN
                RETURN;
            END IF;
            IF EXISTS (
                SELECT FROM pg_roles WHERE rolname = application AND (rolsuper OR rolbypassrls)
            ) THEN
                RAISE EXCEPTION 'the role % is not held to any policy; make it again with NOSUPERUSER NOBYPASSRLS', application;
            END IF;
            SELECT rolname INTO seen FROM pg_roles
                WHERE (rolsuper OR rolbypassrls) AND pg_has_role(application, oid, 'MEMBER');
            IF FOUND THEN
                RAISE EXCEPTION 'the role % belongs to %, which is not held to any policy; take it out of that one, or give the application a role of its own', application, seen;
            END IF;
            IF EXISTS (
                SELECT FROM pg_tables
                WHERE schemaname = 'public' AND pg_has_role(application, tableowner, 'MEMBER')
            ) THEN
                RAISE EXCEPTION 'the role % owns tables or belongs to a role that does, so it could take the policies off them; the application needs a role of its own', application;
            END IF;
            IF NOT has_table_privilege(application, '"Patient"', 'SELECT') THEN
                EXECUTE format('GRANT USAGE ON SCHEMA public TO %I', application);
                EXECUTE format('GRANT SELECT, INSERT, UPDATE, DELETE
                    ON ALL TABLES IN SCHEMA public TO %I', application);
                EXECUTE format('ALTER DEFAULT PRIVILEGES IN SCHEMA public
                    GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO %I', application);
            END IF;
            -- No policy applies to TRUNCATE, so it would empty a table for every practice.
            EXECUTE format('REVOKE TRUNCATE ON %s FROM %I', array_to_string(ours, ', '), application);
            EXECUTE format('REVOKE UPDATE, DELETE ON %s FROM %I', array_to_string(ledgers, ', '), application);
            EXECUTE format('REVOKE ALL ON "_prisma_migrations" FROM %I', application);
            SELECT may || ' ' || own INTO seen
                FROM pg_roles, unnest(ours) AS own, unnest(ARRAY['TRUNCATE', 'DELETE', 'UPDATE']) AS may
                WHERE pg_has_role(application, oid, 'MEMBER')
                    AND (may = 'TRUNCATE' OR own = ANY (ledgers))
                    AND CASE may
                        WHEN 'UPDATE' THEN has_any_column_privilege(oid, own, may)
                        ELSE has_table_privilege(oid, own, may)
                    END;
            IF FOUND THEN
                RAISE EXCEPTION 'the role % may %, because everybody may or a role it belongs to; take that right away', application, seen;
            END IF;
        END $$"#
    )
}
