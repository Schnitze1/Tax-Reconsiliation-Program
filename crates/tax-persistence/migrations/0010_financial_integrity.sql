-- Close direct-writer paths around management acceptance and trial-balance
-- history. Privileged revision advancement is exposed only through one narrow
-- security-definer function; ordinary application roles keep their existing
-- current-revision disposition and draft capabilities.

CREATE OR REPLACE FUNCTION public.enforce_management_acceptance()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $function$
DECLARE
    dependency_only_stale boolean;
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF (NEW.management_accepted OR NEW.review_state = 'accepted')
           AND NOT public.app_can_accept_management(NEW.engagement_id) THEN
            RAISE EXCEPTION 'management acceptance requires a client organisation admin or preparer';
        END IF;
        RETURN NEW;
    END IF;

    -- The only auditor-writable transition on accepted evidence changes the
    -- dependency revision and review state, leaving every acceptance and
    -- provenance field untouched. The privileged import function may repeat the
    -- same dependency-only update for evidence that is already stale.
    dependency_only_stale :=
        OLD.review_state IN ('accepted', 'stale')
        AND NEW.review_state = 'stale'
        AND OLD.management_accepted
        AND NEW.management_accepted
        AND NEW.accepted_revision IS NOT DISTINCT FROM OLD.accepted_revision
        AND NEW.engagement_id IS NOT DISTINCT FROM OLD.engagement_id
        AND NEW.key IS NOT DISTINCT FROM OLD.key
        AND NEW.dependency_key IS NOT DISTINCT FROM OLD.dependency_key
        AND NEW.created_by IS NOT DISTINCT FROM OLD.created_by
        AND NEW.created_at IS NOT DISTINCT FROM OLD.created_at
        AND NEW.dependency_revision > OLD.dependency_revision;

    IF dependency_only_stale
       AND (OLD.review_state = 'accepted' OR current_user = 'tax_security_owner') THEN
        RETURN NEW;
    END IF;

    -- Erasing acceptance is just as privileged as creating it. In particular,
    -- checking only NEW.management_accepted would let an auditor clear all three
    -- fields and bypass the former INSERT-time protection.
    IF (OLD.management_accepted OR NEW.management_accepted OR NEW.review_state = 'accepted')
       AND NOT public.app_can_accept_management(NEW.engagement_id) THEN
        RAISE EXCEPTION 'management acceptance requires a client organisation admin or preparer';
    END IF;
    RETURN NEW;
END
$function$;

CREATE OR REPLACE FUNCTION public.enforce_current_trial_balance_disposition()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $function$
DECLARE
    source_engagement_id uuid;
    source_revision bigint;
    current_revision bigint;
BEGIN
    SELECT r.engagement_id, r.revision
    INTO source_engagement_id, source_revision
    FROM public.trial_balance_revisions AS r
    WHERE r.id = NEW.revision_id;

    IF NOT FOUND THEN
        RAISE EXCEPTION 'trial-balance source revision does not exist';
    END IF;

    SELECT e.trial_balance_revision
    INTO current_revision
    FROM public.engagements AS e
    WHERE e.id = source_engagement_id;

    IF NOT FOUND OR source_revision IS DISTINCT FROM current_revision THEN
        RAISE EXCEPTION 'dispositions are writable only for the engagement current trial-balance revision';
    END IF;
    RETURN NEW;
END
$function$;

DROP TRIGGER IF EXISTS trial_balance_dispositions_require_current_revision
    ON public.trial_balance_dispositions;
CREATE TRIGGER trial_balance_dispositions_require_current_revision
BEFORE INSERT OR UPDATE ON public.trial_balance_dispositions
FOR EACH ROW EXECUTE FUNCTION public.enforce_current_trial_balance_disposition();

CREATE OR REPLACE FUNCTION public.import_trial_balance(
    p_engagement_id uuid,
    p_source_csv text,
    p_gst_basis text,
    p_actor_user_id uuid
)
RETURNS TABLE (revision_id uuid, revision bigint)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $function$
DECLARE
    current_actor uuid;
    locked_revision bigint;
    next_revision bigint;
    new_revision_id uuid;
BEGIN
    current_actor := public.app_current_user_id();
    IF current_actor IS NULL OR p_actor_user_id IS DISTINCT FROM current_actor THEN
        RAISE EXCEPTION 'trial-balance import actor must match the current session user'
            USING ERRCODE = '42501';
    END IF;
    IF NOT public.app_can_write_engagement(p_engagement_id) THEN
        RAISE EXCEPTION 'trial-balance import requires financial write access'
            USING ERRCODE = '42501';
    END IF;
    IF p_source_csv IS NULL OR p_gst_basis IS NULL OR p_gst_basis NOT IN (
        'exclusive', 'inclusive', 'outside', 'mixed', 'unresolved'
    ) THEN
        RAISE EXCEPTION 'trial-balance source and GST basis are required'
            USING ERRCODE = '22023';
    END IF;

    -- The engagement row lock serializes every function caller and makes the
    -- current + 1 calculation atomic. No caller-supplied revision is accepted.
    SELECT e.trial_balance_revision
    INTO locked_revision
    FROM public.engagements AS e
    WHERE e.id = p_engagement_id
    FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'engagement was not found' USING ERRCODE = '42501';
    END IF;
    IF locked_revision = 9223372036854775807 THEN
        RAISE EXCEPTION 'trial-balance revision overflow' USING ERRCODE = '22003';
    END IF;
    next_revision := locked_revision + 1;

    INSERT INTO public.trial_balance_revisions (
        engagement_id, revision, source_csv, gst_basis, imported_by
    ) VALUES (
        p_engagement_id, next_revision, p_source_csv, p_gst_basis, current_actor
    ) RETURNING id INTO new_revision_id;

    UPDATE public.engagements
    SET trial_balance_revision = next_revision, updated_at = statement_timestamp()
    WHERE id = p_engagement_id;

    UPDATE public.adjustment_groups
    SET dependency_revision = next_revision,
        review_state = CASE
            WHEN management_accepted AND accepted_revision IS DISTINCT FROM next_revision
            THEN 'stale' ELSE review_state END,
        updated_at = statement_timestamp()
    WHERE engagement_id = p_engagement_id AND dependency_key = 'trial-balance';

    INSERT INTO public.audit_events (engagement_id, actor_user_id, event_type, payload)
    VALUES (
        p_engagement_id,
        current_actor,
        'trial_balance.imported',
        jsonb_build_object('revision', next_revision)
    );

    revision_id := new_revision_id;
    revision := next_revision;
    RETURN NEXT;
END
$function$;

-- tax_app can read source history but cannot invent it, and cannot advance the
-- engagement pointer outside the privileged function above.
REVOKE INSERT ON public.trial_balance_revisions FROM tax_app;
REVOKE UPDATE (trial_balance_revision) ON public.engagements FROM tax_app;

-- The function owner receives only the columns required by its implementation.
-- It has no LOGIN and PUBLIC receives no EXECUTE privilege.
GRANT SELECT ON public.adjustment_groups TO tax_security_owner;
GRANT SELECT ON public.trial_balance_revisions TO tax_security_owner;
GRANT INSERT (engagement_id, revision, source_csv, gst_basis, imported_by)
    ON public.trial_balance_revisions TO tax_security_owner;
GRANT UPDATE (trial_balance_revision, updated_at)
    ON public.engagements TO tax_security_owner;
GRANT UPDATE (dependency_revision, review_state, updated_at)
    ON public.adjustment_groups TO tax_security_owner;
GRANT INSERT (engagement_id, actor_user_id, event_type, payload)
    ON public.audit_events TO tax_security_owner;
GRANT USAGE, SELECT ON SEQUENCE public.audit_events_id_seq TO tax_security_owner;

GRANT CREATE ON SCHEMA public TO tax_security_owner;
ALTER FUNCTION public.import_trial_balance(uuid, text, text, uuid)
    OWNER TO tax_security_owner;
REVOKE CREATE ON SCHEMA public FROM tax_security_owner;

REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM PUBLIC;
REVOKE ALL ON FUNCTION public.import_trial_balance(uuid, text, text, uuid) FROM tax_app;
GRANT EXECUTE ON FUNCTION public.import_trial_balance(uuid, text, text, uuid) TO tax_app;
