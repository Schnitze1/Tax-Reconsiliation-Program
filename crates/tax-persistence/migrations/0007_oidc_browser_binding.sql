-- Bind each OIDC flow to the browser that initiated it. Only a SHA-256 hash of
-- the independent browser secret is stored. Legacy rows remain unconsumable
-- because a NULL binding cannot match a callback cookie.
ALTER TABLE public.oidc_flows
    ADD COLUMN browser_binding_hash text;
ALTER TABLE public.oidc_flows
    ADD CONSTRAINT oidc_flows_browser_binding_hash_format
    CHECK (browser_binding_hash IS NULL OR browser_binding_hash ~ '^[0-9a-f]{64}$');

GRANT INSERT (browser_binding_hash) ON public.oidc_flows TO tax_auth;
