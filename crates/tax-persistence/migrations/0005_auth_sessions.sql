-- Separate session/OIDC authentication from engagement-data access. Existing
-- sessions remain valid schema-wise because their CSRF hash is nullable until
-- they are replaced by the authentication service.

ALTER TABLE public.sessions
    ADD COLUMN csrf_token_hash text;
ALTER TABLE public.sessions
    ADD CONSTRAINT sessions_csrf_token_hash_format
    CHECK (csrf_token_hash IS NULL OR csrf_token_hash ~ '^[0-9a-f]{64}$');

CREATE TABLE public.oidc_flows (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    state_hash text NOT NULL UNIQUE CHECK (state_hash ~ '^[0-9a-f]{64}$'),
    nonce text NOT NULL CHECK (char_length(nonce) > 0),
    pkce_verifier text NOT NULL CHECK (char_length(pkce_verifier) > 0),
    created_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    expires_at timestamptz NOT NULL,
    consumed_at timestamptz,
    CHECK (expires_at > created_at),
    CHECK (consumed_at IS NULL OR consumed_at >= created_at)
);

CREATE INDEX oidc_flows_expiry_idx
    ON public.oidc_flows (expires_at, consumed_at);

ALTER TABLE public.oidc_flows ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.oidc_flows FORCE ROW LEVEL SECURITY;

-- Consumption is one-way and uses the current statement's database timestamp.
-- Column privileges below prevent changes to state, nonce, verifier, or expiry.
CREATE OR REPLACE FUNCTION public.enforce_oidc_flow_single_use()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $function$
BEGIN
    IF OLD.consumed_at IS NOT NULL THEN
        RAISE EXCEPTION 'OIDC flow has already been consumed';
    END IF;
    IF OLD.expires_at <= statement_timestamp() THEN
        RAISE EXCEPTION 'OIDC flow has expired';
    END IF;
    NEW.consumed_at := statement_timestamp();
    RETURN NEW;
END
$function$;

CREATE TRIGGER oidc_flows_single_use
BEFORE UPDATE OF consumed_at ON public.oidc_flows
FOR EACH ROW EXECUTE FUNCTION public.enforce_oidc_flow_single_use();

-- Remove every inherited/default table privilege before granting the narrow
-- authentication surface. In particular, tax_auth receives no engagement,
-- grant, organisation-membership, audit, sequence, or helper-function access.
REVOKE ALL ON ALL TABLES IN SCHEMA public FROM tax_auth;
REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM tax_auth;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM tax_auth;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM PUBLIC;

GRANT USAGE ON SCHEMA public TO tax_auth;
GRANT SELECT ON public.users TO tax_auth;
GRANT SELECT, INSERT, UPDATE ON public.oidc_identities TO tax_auth;
GRANT SELECT ON public.sessions TO tax_auth;
GRANT INSERT (id, user_id, token_hash, csrf_token_hash, expires_at, idle_expires_at)
    ON public.sessions TO tax_auth;
GRANT UPDATE (idle_expires_at, revoked_at, updated_at)
    ON public.sessions TO tax_auth;
GRANT SELECT ON public.oidc_flows TO tax_auth;
GRANT INSERT (state_hash, nonce, pkce_verifier, expires_at)
    ON public.oidc_flows TO tax_auth;
GRANT UPDATE (consumed_at) ON public.oidc_flows TO tax_auth;

CREATE POLICY users_auth_select ON public.users
AS PERMISSIVE FOR SELECT TO tax_auth
USING (true);

CREATE POLICY oidc_identities_auth_select ON public.oidc_identities
AS PERMISSIVE FOR SELECT TO tax_auth
USING (true);
CREATE POLICY oidc_identities_auth_insert ON public.oidc_identities
AS PERMISSIVE FOR INSERT TO tax_auth
WITH CHECK (true);
CREATE POLICY oidc_identities_auth_update ON public.oidc_identities
AS PERMISSIVE FOR UPDATE TO tax_auth
USING (true) WITH CHECK (true);

CREATE POLICY sessions_auth_select ON public.sessions
AS PERMISSIVE FOR SELECT TO tax_auth
USING (true);
CREATE POLICY sessions_auth_insert ON public.sessions
AS PERMISSIVE FOR INSERT TO tax_auth
WITH CHECK (true);
CREATE POLICY sessions_auth_update ON public.sessions
AS PERMISSIVE FOR UPDATE TO tax_auth
USING (true) WITH CHECK (true);

CREATE POLICY oidc_flows_auth_select ON public.oidc_flows
AS PERMISSIVE FOR SELECT TO tax_auth
USING (true);
CREATE POLICY oidc_flows_auth_insert ON public.oidc_flows
AS PERMISSIVE FOR INSERT TO tax_auth
WITH CHECK (true);
CREATE POLICY oidc_flows_auth_update ON public.oidc_flows
AS PERMISSIVE FOR UPDATE TO tax_auth
USING (true) WITH CHECK (true);
