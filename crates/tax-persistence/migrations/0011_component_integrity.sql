-- Accepted adjustment content is immutable to auditors. An authorized client
-- component addition invalidates acceptance atomically and records exactly one
-- component-change audit before the component itself is inserted.

-- now() is transaction_timestamp(), so a default-created parent can be
-- distinguished reliably from an older parent updated in the same transaction.
ALTER TABLE public.adjustment_groups
    ALTER COLUMN created_at SET DEFAULT now();

CREATE OR REPLACE FUNCTION public.enforce_adjustment_component_integrity()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $function$
DECLARE
    parent record;
    current_actor uuid;
BEGIN
    -- Lock the parent so concurrent component additions cannot both preserve or
    -- invalidate the same acceptance snapshot. Only a parent created in this
    -- transaction is exempt as genuine initial group/component creation.
    SELECT g.id, g.engagement_id, g.key, g.review_state, g.created_at
    INTO parent
    FROM public.adjustment_groups AS g
    WHERE g.id = NEW.group_id
    FOR UPDATE;
    IF NOT FOUND THEN
        RETURN NEW;
    END IF;

    -- now()/transaction_timestamp() identifies initial creation. An older row
    -- updated earlier in this transaction retains its original created_at and is
    -- therefore not exempt; no mutable transaction ID is consulted.
    IF parent.review_state IN ('accepted', 'stale')
       AND parent.created_at = transaction_timestamp() THEN
        RETURN NEW;
    END IF;

    IF parent.review_state IN ('accepted', 'stale') THEN
        current_actor := public.app_current_user_id();
        IF current_actor IS NULL
           OR NOT public.app_can_accept_management(parent.engagement_id) THEN
            RAISE EXCEPTION 'accepted component changes require a client organisation admin or preparer'
                USING ERRCODE = '42501';
        END IF;

        UPDATE public.adjustment_groups
        SET review_state = 'modified',
            accepted_revision = NULL,
            management_accepted = false,
            updated_at = statement_timestamp()
        WHERE id = parent.id;

        INSERT INTO public.audit_events (
            engagement_id, actor_user_id, event_type, payload
        ) VALUES (
            parent.engagement_id,
            current_actor,
            'adjustment_component.added',
            jsonb_build_object(
                'group_id', NEW.group_id,
                'group_key', parent.key,
                'component_key', NEW.key,
                'actor_user_id', current_actor
            )
        );
    END IF;
    RETURN NEW;
END
$function$;

CREATE TRIGGER adjustment_components_enforce_integrity
BEFORE INSERT ON public.adjustment_components
FOR EACH ROW EXECUTE FUNCTION public.enforce_adjustment_component_integrity();

-- Trigger functions are implementation details, not application-callable API.
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM PUBLIC;
