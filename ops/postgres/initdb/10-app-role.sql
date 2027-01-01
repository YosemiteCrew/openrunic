-- Creates the role the API connects as, which is NOT the role that owns the schema.
--
-- Row-level security is this deployment's last line of tenant isolation, and it has one property that decides where it
-- can run: a SUPERUSER bypasses every policy, silently and completely. The official Postgres image's POSTGRES_USER is a
-- superuser created by initdb, so an API pointed at it works perfectly and proves nothing: every query returns the right
-- rows because the application narrowed them, and the backstop underneath was never asked.
--
-- So the API gets its own login role. It is not a superuser, does not hold BYPASSRLS, and does not own the tables, so
-- every policy applies to it. The migrations set FORCE ROW LEVEL SECURITY, so they would apply even if it did. A query
-- that reaches Postgres without declaring `openrunic.tenant_id` then returns nothing rather than everything, which is
-- the direction this failure should go.
--
-- Only the role is here. Its privileges are granted by `migrate`, which runs as the owner, refuses a role holding
-- SUPERUSER or BYPASSRLS, and grants them to a role that has none yet. A restore has the same program grant them. Doing
-- it there rather than here means one description of what this role may do, in the place that also creates the policies
-- it is subject to. `migrate` keeps the owner: it creates tables, and this role must not be able to.
--
-- The image runs this once, on an empty data directory, as POSTGRES_USER in POSTGRES_DB, and stops at the first error. A
-- deployment upgrading an existing volume creates the role by hand; crates/database/README.md and docs/self-hosting.md
-- both carry the statement.

-- psql reads both from the environment it inherits. On its command line, anything else on the machine could read them.
-- One that is not set stays empty.
\set approle ''
\getenv approle OPENRUNIC_DB_APP_USER
\set appsecret ''
\getenv appsecret OPENRUNIC_DB_APP_PASSWORD

SELECT :'approle' = '' OR :'appsecret' = '' AS is_missing
\gset
\if :is_missing
DO $$ BEGIN
  RAISE EXCEPTION 'OPENRUNIC_DB_APP_USER and OPENRUNIC_DB_APP_PASSWORD are both required'
    USING HINT = 'See .env.example, or run cargo ops setup.';
END $$;
\endif

-- `format` quotes a name (%I) and a text (%L) the way Postgres itself would, so whatever is in them stays a value.
SELECT format('CREATE ROLE %I LOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE INHERIT', :'approle')
\gexec

-- A statement of its own. The server writes one that fails into its log, and the one above fails when there is such a
-- role already.
SELECT format('ALTER ROLE %I PASSWORD %L', :'approle', :'appsecret')
\gexec

-- Connect and nothing else. Every table privilege comes from the migration.
SELECT format('GRANT CONNECT ON DATABASE %I TO %I', current_database(), :'approle')
\gexec
