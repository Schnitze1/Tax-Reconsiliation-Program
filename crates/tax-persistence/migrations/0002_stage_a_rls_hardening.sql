-- Stage A hardens session-scoped authorization without changing role topology,
-- dropping objects, or rebuilding any application data.

-- now() is fixed at transaction start. Expiry must instead advance with each
-- statement so an already-open transaction cannot retain expired identity.
CREATE OR REPLACE FUNCTION public.app_current_user_id()
RETURNS uuid
LANGUAGE plpgsql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $function$
DECLARE
    raw_session_id text;
    session_uuid uuid;
    session_user_id uuid;
BEGIN
    raw_session_id := current_setting('app.session_id', true);
    IF raw_session_id IS NULL OR raw_session_id = '' THEN
        RETURN NULL;
    END IF;

    BEGIN
        session_uuid := raw_session_id::uuid;
    EXCEPTION WHEN invalid_text_representation THEN
        RETURN NULL;
    END;

    SELECT s.user_id INTO session_user_id
    FROM public.sessions AS s
    WHERE s.id = session_uuid
      AND s.revoked_at IS NULL
      AND s.expires_at > statement_timestamp()
      AND s.idle_expires_at > statement_timestamp();

    RETURN session_user_id;
END
$function$;

CREATE OR REPLACE FUNCTION public.app_has_engagement_access(engagement_uuid uuid)
RETURNS boolean
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $function$
    SELECT EXISTS (
        SELECT FROM public.engagements AS e
        WHERE e.id = engagement_uuid
          AND (
            EXISTS (
                SELECT FROM public.organisation_memberships AS m
                WHERE m.organisation_id = e.client_organisation_id
                  AND m.user_id = public.app_current_user_id()
            )
            OR EXISTS (
                SELECT FROM public.engagement_grants AS g
                JOIN public.organisation_memberships AS m
                  ON m.organisation_id = g.auditor_organisation_id
                WHERE g.engagement_id = e.id
                  AND m.user_id = public.app_current_user_id()
                  AND g.revoked_at IS NULL
                  AND g.valid_from <= statement_timestamp()
                  AND g.valid_until > statement_timestamp()
            )
          )
    );
$function$;

-- Organisation admins may maintain an engagement regardless of who created it,
-- but creation provenance itself may never be rewritten.
DROP POLICY engagements_update ON public.engagements;
CREATE POLICY engagements_update ON public.engagements
AS PERMISSIVE FOR UPDATE TO tax_app
USING (public.app_is_org_admin(client_organisation_id))
WITH CHECK (public.app_is_org_admin(client_organisation_id));

CREATE OR REPLACE FUNCTION public.prevent_creation_provenance_mutation()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $function$
BEGIN
    IF NEW.created_by IS DISTINCT FROM OLD.created_by THEN
        RAISE EXCEPTION '% created_by is immutable', TG_TABLE_NAME;
    END IF;
    IF NEW.created_at IS DISTINCT FROM OLD.created_at THEN
        RAISE EXCEPTION '% created_at is immutable', TG_TABLE_NAME;
    END IF;
    RETURN NEW;
END
$function$;

CREATE TRIGGER engagements_creation_provenance_immutable
BEFORE UPDATE OF created_by, created_at ON public.engagements
FOR EACH ROW EXECUTE FUNCTION public.prevent_creation_provenance_mutation();

CREATE TRIGGER engagement_grants_creation_provenance_immutable
BEFORE UPDATE OF created_by, created_at ON public.engagement_grants
FOR EACH ROW EXECUTE FUNCTION public.prevent_creation_provenance_mutation();

DROP POLICY engagement_grants_insert ON public.engagement_grants;
CREATE POLICY engagement_grants_insert ON public.engagement_grants
AS PERMISSIVE FOR INSERT TO tax_app
WITH CHECK (
    public.app_is_engagement_client_admin(engagement_id)
    AND created_by = public.app_current_user_id()
);

-- Client engagement administrators can administer every grant. Auditors can
-- inspect only grants targeted at their own organisation, even when another
-- grant gives them access to the same engagement.
DROP POLICY engagement_grants_select ON public.engagement_grants;
CREATE POLICY engagement_grants_select ON public.engagement_grants
AS PERMISSIVE FOR SELECT TO tax_app
USING (
    public.app_is_engagement_client_admin(engagement_id)
    OR public.app_is_org_member(auditor_organisation_id)
);

-- Preserve name maintenance while preventing type changes after organisations
-- are referenced by engagements or grants.
REVOKE UPDATE ON public.organisations FROM tax_app;
GRANT UPDATE (name, updated_at) ON public.organisations TO tax_app;

-- Audit IDs and timestamps must come only from database defaults. Keep the
-- existing sequence privileges needed for the generated identity default.
REVOKE INSERT ON public.audit_events FROM tax_app;
GRANT INSERT (engagement_id, actor_user_id, event_type, payload)
ON public.audit_events TO tax_app;
