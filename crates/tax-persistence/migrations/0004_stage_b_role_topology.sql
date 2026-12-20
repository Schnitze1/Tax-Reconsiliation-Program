-- Stage B separates migration ownership from security-definer execution.
-- tax_migrator owns all tables and invoker functions. Only the narrowly scoped
-- security-definer helpers are transferred to the NOLOGIN BYPASSRLS owner.
-- PostgreSQL requires CREATE on the schema during ownership transfer. The
-- migration revokes that temporary privilege immediately afterward.
GRANT CREATE ON SCHEMA public TO tax_security_owner;

ALTER FUNCTION public.enforce_grant_auditor_organisation()
    OWNER TO tax_security_owner;
ALTER FUNCTION public.app_current_user_id()
    OWNER TO tax_security_owner;
ALTER FUNCTION public.app_is_org_member(uuid)
    OWNER TO tax_security_owner;
ALTER FUNCTION public.app_is_org_admin(uuid)
    OWNER TO tax_security_owner;
ALTER FUNCTION public.app_has_engagement_access(uuid)
    OWNER TO tax_security_owner;
ALTER FUNCTION public.app_is_engagement_client_admin(uuid)
    OWNER TO tax_security_owner;

REVOKE CREATE ON SCHEMA public FROM tax_security_owner;

REVOKE ALL ON ALL TABLES IN SCHEMA public FROM tax_security_owner;
REVOKE ALL ON ALL SEQUENCES IN SCHEMA public FROM tax_security_owner;
GRANT SELECT ON
    public.organisations,
    public.sessions,
    public.organisation_memberships,
    public.engagements,
    public.engagement_grants
TO tax_security_owner;

-- Functions created after earlier REVOKE statements must not regain the
-- PostgreSQL default PUBLIC EXECUTE privilege. tax_app receives only the
-- intended authorization helpers; trigger functions are not directly callable.
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM PUBLIC;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM tax_app;
GRANT EXECUTE ON FUNCTION public.app_current_user_id() TO tax_app;
GRANT EXECUTE ON FUNCTION public.app_is_org_member(uuid) TO tax_app;
GRANT EXECUTE ON FUNCTION public.app_is_org_admin(uuid) TO tax_app;
GRANT EXECUTE ON FUNCTION public.app_has_engagement_access(uuid) TO tax_app;
GRANT EXECUTE ON FUNCTION public.app_is_engagement_client_admin(uuid) TO tax_app;
