-- Permit atomic CSRF rotation after validating the opaque session credential.
-- No table, identity, session, or engagement data is changed by this migration.
GRANT UPDATE (csrf_token_hash) ON public.sessions TO tax_auth;
