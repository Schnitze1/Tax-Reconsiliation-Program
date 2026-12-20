-- Cluster-local role bootstrap. Run as the PostgreSQL administrator before
-- applying migrations in a fresh database. This does not create or reset any
-- database, schema, table, or application data.
DO $bootstrap$
DECLARE
    extension_function regprocedure;
BEGIN
    -- Serialize first-time role creation across concurrent test processes.
    PERFORM pg_advisory_xact_lock(741852963);

    IF NOT EXISTS (SELECT FROM pg_catalog.pg_roles WHERE rolname = 'tax_app') THEN
        CREATE ROLE tax_app;
    END IF;
    IF NOT EXISTS (SELECT FROM pg_catalog.pg_roles WHERE rolname = 'tax_auth') THEN
        CREATE ROLE tax_auth;
    END IF;
    IF NOT EXISTS (SELECT FROM pg_catalog.pg_roles WHERE rolname = 'tax_migrator') THEN
        CREATE ROLE tax_migrator;
    END IF;
    IF NOT EXISTS (SELECT FROM pg_catalog.pg_roles WHERE rolname = 'tax_security_owner') THEN
        CREATE ROLE tax_security_owner;
    END IF;

    ALTER ROLE tax_app
        NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE INHERIT NOBYPASSRLS;
    ALTER ROLE tax_auth
        NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE INHERIT NOBYPASSRLS;
    ALTER ROLE tax_migrator
        NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE INHERIT NOBYPASSRLS;
    ALTER ROLE tax_security_owner
        NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE INHERIT BYPASSRLS;

    -- Membership permits migration-time ownership assignment. BYPASSRLS is a
    -- role attribute and is not inherited by tax_migrator.
    GRANT tax_security_owner TO tax_migrator;
    REVOKE tax_security_owner FROM tax_app;
    REVOKE tax_security_owner FROM tax_auth;
    REVOKE tax_app FROM tax_auth;
    EXECUTE 'CREATE EXTENSION IF NOT EXISTS vector';
    FOR extension_function IN
        SELECT procedure.oid::regprocedure
        FROM pg_proc AS procedure
        JOIN pg_depend AS dependency
          ON dependency.classid = 'pg_proc'::regclass
         AND dependency.objid = procedure.oid
         AND dependency.refclassid = 'pg_extension'::regclass
        JOIN pg_extension AS extension
          ON extension.oid = dependency.refobjid
        WHERE extension.extname = 'vector'
          AND procedure.pronamespace = 'public'::regnamespace
    LOOP
        EXECUTE format('ALTER FUNCTION %s OWNER TO tax_migrator', extension_function);
    END LOOP;
    EXECUTE 'REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM PUBLIC';
END
$bootstrap$;
