-- Financial engagement persistence. Source CSV remains authoritative for trial-
-- balance amounts; dispositions, review metadata, and statutory assessments are
-- persisted separately and reconstructed through the domain on every read.

ALTER TABLE public.engagements
    ADD COLUMN entity_name text NOT NULL DEFAULT '',
    ADD COLUMN entity_kind text NOT NULL DEFAULT 'private_company',
    ADD COLUMN group_status text NOT NULL DEFAULT 'standalone',
    ADD COLUMN period_start date NOT NULL DEFAULT '2025-07-01',
    ADD COLUMN period_end date NOT NULL DEFAULT '2026-06-30',
    ADD COLUMN currency text NOT NULL DEFAULT 'AUD',
    ADD COLUMN trial_balance_revision bigint NOT NULL DEFAULT 0;

ALTER TABLE public.engagements
    ADD CONSTRAINT engagements_entity_kind_check
        CHECK (entity_kind IN ('private_company', 'public_company')),
    ADD CONSTRAINT engagements_group_status_check
        CHECK (group_status IN ('standalone', 'tax_consolidated', 'consolidated', 'global')),
    ADD CONSTRAINT engagements_period_check CHECK (period_end > period_start),
    ADD CONSTRAINT engagements_currency_check CHECK (currency ~ '^[A-Z]{3}$'),
    ADD CONSTRAINT engagements_trial_balance_revision_check
        CHECK (trial_balance_revision >= 0);

CREATE TABLE public.trial_balance_revisions (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    engagement_id uuid NOT NULL REFERENCES public.engagements (id) ON DELETE CASCADE,
    revision bigint NOT NULL CHECK (revision > 0),
    source_csv text NOT NULL,
    gst_basis text NOT NULL CHECK (
        gst_basis IN ('exclusive', 'inclusive', 'outside', 'mixed', 'unresolved')
    ),
    imported_by uuid NOT NULL REFERENCES public.users (id) ON DELETE RESTRICT,
    imported_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    UNIQUE (engagement_id, revision)
);

CREATE TABLE public.trial_balance_dispositions (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    revision_id uuid NOT NULL REFERENCES public.trial_balance_revisions (id) ON DELETE CASCADE,
    account_code text NOT NULL CHECK (btrim(account_code) <> ''),
    status text NOT NULL CHECK (status IN ('included', 'excluded', 'unresolved')),
    canonical_account text,
    exclusion_reason text,
    created_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    UNIQUE (revision_id, account_code),
    CHECK (
        (status = 'included' AND canonical_account IS NOT NULL
            AND btrim(canonical_account) <> '' AND exclusion_reason IS NULL)
        OR (status = 'excluded' AND exclusion_reason IS NOT NULL
            AND btrim(exclusion_reason) <> '' AND canonical_account IS NULL)
        OR (status = 'unresolved' AND canonical_account IS NULL AND exclusion_reason IS NULL)
    )
);

CREATE TABLE public.adjustment_groups (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    engagement_id uuid NOT NULL REFERENCES public.engagements (id) ON DELETE CASCADE,
    key text NOT NULL CHECK (btrim(key) <> ''),
    dependency_key text NOT NULL CHECK (btrim(dependency_key) <> ''),
    dependency_revision bigint NOT NULL CHECK (dependency_revision >= 0),
    accepted_revision bigint CHECK (accepted_revision >= 0),
    management_accepted boolean NOT NULL DEFAULT false,
    review_state text NOT NULL DEFAULT 'unreviewed' CHECK (
        review_state IN ('unreviewed', 'accepted', 'modified', 'rejected', 'stale')
    ),
    created_by uuid NOT NULL REFERENCES public.users (id) ON DELETE RESTRICT,
    created_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    UNIQUE (engagement_id, key),
    CHECK (
        (management_accepted AND accepted_revision IS NOT NULL)
        OR (NOT management_accepted AND accepted_revision IS NULL)
    ),
    CHECK (
        review_state <> 'accepted'
        OR (management_accepted AND accepted_revision = dependency_revision)
    ),
    CHECK (
        review_state <> 'stale'
        OR (management_accepted AND accepted_revision <> dependency_revision)
    ),
    CHECK (review_state IN ('accepted', 'stale') = management_accepted)
);

CREATE TABLE public.adjustment_components (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    group_id uuid NOT NULL REFERENCES public.adjustment_groups (id) ON DELETE CASCADE,
    key text NOT NULL CHECK (btrim(key) <> ''),
    position integer NOT NULL CHECK (position >= 0),
    kind text NOT NULL CHECK (kind IN (
        'accounting_depreciation', 'tax_depreciation', 'fines_and_penalties',
        'entertainment', 'leave_provisions', 'prepayments',
        'accounting_disposal_gain_loss', 'taxable_disposal_gain_loss', 'other_adjustment'
    )),
    amount text NOT NULL CHECK (btrim(amount) <> ''),
    direction text NOT NULL CHECK (direction IN ('add_back', 'deduction')),
    classification text NOT NULL CHECK (
        classification IN ('permanent', 'timing', 'capital', 'non_assessable')
    ),
    origin text NOT NULL CHECK (origin IN (
        'manual', 'imported', 'ocr_assisted', 'ai_proposed', 'deterministic_calculation'
    )),
    calculation_status text NOT NULL CHECK (
        calculation_status IN ('system_calculated', 'manual_evidence_linked')
    ),
    evidence_reference text,
    disposal_type text CHECK (disposal_type IN (
        'capital', 'depreciating_asset_balancing', 'revenue_asset'
    )),
    created_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    UNIQUE (group_id, key),
    UNIQUE (group_id, position),
    CHECK (
        (kind = 'taxable_disposal_gain_loss' AND disposal_type IS NOT NULL)
        OR (kind <> 'taxable_disposal_gain_loss' AND disposal_type IS NULL)
    ),
    CHECK (
        (origin = 'deterministic_calculation' AND calculation_status = 'system_calculated')
        OR (origin <> 'deterministic_calculation'
            AND calculation_status = 'manual_evidence_linked'
            AND evidence_reference IS NOT NULL
            AND btrim(evidence_reference) <> '')
    )
);

CREATE INDEX adjustment_groups_engagement_idx
    ON public.adjustment_groups (engagement_id, created_at, key);
CREATE INDEX adjustment_components_group_idx
    ON public.adjustment_components (group_id, position);

CREATE TABLE public.bre_assessments (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    engagement_id uuid NOT NULL REFERENCES public.engagements (id) ON DELETE CASCADE,
    rule_version text NOT NULL CHECK (btrim(rule_version) <> ''),
    status text NOT NULL CHECK (
        status IN ('eligible', 'ineligible', 'insufficient_evidence', 'unsupported')
    ),
    reasons jsonb NOT NULL CHECK (jsonb_typeof(reasons) = 'array'),
    missing_fields jsonb NOT NULL CHECK (jsonb_typeof(missing_fields) = 'array'),
    passive_ratio text,
    aggregated_turnover text,
    assessable_income text,
    bre_passive_income text,
    corporate_tax_entity_confirmed boolean,
    aggregation_complete boolean,
    passive_income_classification_complete boolean,
    period_start date NOT NULL,
    period_end date NOT NULL,
    group_status text NOT NULL CHECK (
        group_status IN ('standalone', 'tax_consolidated', 'consolidated', 'global')
    ),
    assessed_by uuid NOT NULL REFERENCES public.users (id) ON DELETE RESTRICT,
    assessed_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    CHECK (period_end > period_start)
);

CREATE INDEX bre_assessments_engagement_idx
    ON public.bre_assessments (engagement_id, assessed_at DESC, id DESC);

-- General financial writes include client preparers and explicitly granted audit
-- roles. Management acceptance is deliberately a separate, narrower decision.
CREATE OR REPLACE FUNCTION public.app_can_write_engagement(engagement_uuid uuid)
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
                  AND m.role IN ('org_admin', 'preparer')
            )
            OR EXISTS (
                SELECT FROM public.engagement_grants AS g
                JOIN public.organisation_memberships AS m
                  ON m.organisation_id = g.auditor_organisation_id
                WHERE g.engagement_id = e.id
                  AND m.user_id = public.app_current_user_id()
                  AND m.role IN ('auditor', 'audit_manager', 'partner')
                  AND g.revoked_at IS NULL
                  AND g.valid_from <= statement_timestamp()
                  AND g.valid_until > statement_timestamp()
            )
          )
    );
$function$;

CREATE OR REPLACE FUNCTION public.app_can_accept_management(engagement_uuid uuid)
RETURNS boolean
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $function$
    SELECT EXISTS (
        SELECT FROM public.engagements AS e
        JOIN public.organisation_memberships AS m
          ON m.organisation_id = e.client_organisation_id
        WHERE e.id = engagement_uuid
          AND m.user_id = public.app_current_user_id()
          AND m.role IN ('org_admin', 'preparer')
    );
$function$;

-- RLS protects INSERT acceptance. This trigger additionally protects transitions
-- on existing rows while still allowing an auditor's trial-balance import to make
-- a previously accepted group stale without changing its acceptance evidence.
CREATE OR REPLACE FUNCTION public.enforce_management_acceptance()
RETURNS trigger
LANGUAGE plpgsql
SET search_path = public, pg_temp
AS $function$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.management_accepted
           AND NOT public.app_can_accept_management(NEW.engagement_id) THEN
            RAISE EXCEPTION 'management acceptance requires a client organisation admin or preparer';
        END IF;
        RETURN NEW;
    END IF;

    IF NEW.management_accepted
       AND (
           NEW.management_accepted IS DISTINCT FROM OLD.management_accepted
           OR NEW.accepted_revision IS DISTINCT FROM OLD.accepted_revision
           OR (NEW.review_state = 'accepted' AND OLD.review_state <> 'accepted')
       )
       AND NOT public.app_can_accept_management(NEW.engagement_id) THEN
        RAISE EXCEPTION 'management acceptance requires a client organisation admin or preparer';
    END IF;
    RETURN NEW;
END
$function$;

CREATE TRIGGER adjustment_groups_enforce_management_acceptance
BEFORE INSERT OR UPDATE ON public.adjustment_groups
FOR EACH ROW EXECUTE FUNCTION public.enforce_management_acceptance();

CREATE TRIGGER adjustment_groups_creation_provenance_immutable
BEFORE UPDATE OF created_by, created_at ON public.adjustment_groups
FOR EACH ROW EXECUTE FUNCTION public.prevent_creation_provenance_mutation();

DROP POLICY engagements_update ON public.engagements;
CREATE POLICY engagements_update ON public.engagements
AS PERMISSIVE FOR UPDATE TO tax_app
USING (public.app_can_write_engagement(id))
WITH CHECK (public.app_can_write_engagement(id));

ALTER TABLE public.trial_balance_revisions ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.trial_balance_revisions FORCE ROW LEVEL SECURITY;
ALTER TABLE public.trial_balance_dispositions ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.trial_balance_dispositions FORCE ROW LEVEL SECURITY;
ALTER TABLE public.adjustment_groups ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.adjustment_groups FORCE ROW LEVEL SECURITY;
ALTER TABLE public.adjustment_components ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.adjustment_components FORCE ROW LEVEL SECURITY;
ALTER TABLE public.bre_assessments ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.bre_assessments FORCE ROW LEVEL SECURITY;

CREATE POLICY trial_balance_revisions_select ON public.trial_balance_revisions
AS PERMISSIVE FOR SELECT TO tax_app
USING (public.app_has_engagement_access(engagement_id));
CREATE POLICY trial_balance_revisions_insert ON public.trial_balance_revisions
AS PERMISSIVE FOR INSERT TO tax_app
WITH CHECK (
    public.app_can_write_engagement(engagement_id)
    AND imported_by = public.app_current_user_id()
);

CREATE POLICY trial_balance_dispositions_select ON public.trial_balance_dispositions
AS PERMISSIVE FOR SELECT TO tax_app
USING (EXISTS (
    SELECT FROM public.trial_balance_revisions AS r
    WHERE r.id = revision_id AND public.app_has_engagement_access(r.engagement_id)
));
CREATE POLICY trial_balance_dispositions_insert ON public.trial_balance_dispositions
AS PERMISSIVE FOR INSERT TO tax_app
WITH CHECK (EXISTS (
    SELECT FROM public.trial_balance_revisions AS r
    WHERE r.id = revision_id AND public.app_can_write_engagement(r.engagement_id)
));
CREATE POLICY trial_balance_dispositions_update ON public.trial_balance_dispositions
AS PERMISSIVE FOR UPDATE TO tax_app
USING (EXISTS (
    SELECT FROM public.trial_balance_revisions AS r
    WHERE r.id = revision_id AND public.app_can_write_engagement(r.engagement_id)
))
WITH CHECK (EXISTS (
    SELECT FROM public.trial_balance_revisions AS r
    WHERE r.id = revision_id AND public.app_can_write_engagement(r.engagement_id)
));

CREATE POLICY adjustment_groups_select ON public.adjustment_groups
AS PERMISSIVE FOR SELECT TO tax_app
USING (public.app_has_engagement_access(engagement_id));
CREATE POLICY adjustment_groups_insert ON public.adjustment_groups
AS PERMISSIVE FOR INSERT TO tax_app
WITH CHECK (
    public.app_can_write_engagement(engagement_id)
    AND created_by = public.app_current_user_id()
    AND (NOT management_accepted OR public.app_can_accept_management(engagement_id))
);
CREATE POLICY adjustment_groups_update ON public.adjustment_groups
AS PERMISSIVE FOR UPDATE TO tax_app
USING (public.app_can_write_engagement(engagement_id))
WITH CHECK (
    public.app_can_write_engagement(engagement_id)
    AND (
        NOT management_accepted
        OR accepted_revision IS DISTINCT FROM dependency_revision
        OR public.app_can_accept_management(engagement_id)
    )
);

CREATE POLICY adjustment_components_select ON public.adjustment_components
AS PERMISSIVE FOR SELECT TO tax_app
USING (EXISTS (
    SELECT FROM public.adjustment_groups AS g
    WHERE g.id = group_id AND public.app_has_engagement_access(g.engagement_id)
));
CREATE POLICY adjustment_components_insert ON public.adjustment_components
AS PERMISSIVE FOR INSERT TO tax_app
WITH CHECK (EXISTS (
    SELECT FROM public.adjustment_groups AS g
    WHERE g.id = group_id AND public.app_can_write_engagement(g.engagement_id)
));

CREATE POLICY bre_assessments_select ON public.bre_assessments
AS PERMISSIVE FOR SELECT TO tax_app
USING (public.app_has_engagement_access(engagement_id));
CREATE POLICY bre_assessments_insert ON public.bre_assessments
AS PERMISSIVE FOR INSERT TO tax_app
WITH CHECK (
    public.app_can_write_engagement(engagement_id)
    AND assessed_by = public.app_current_user_id()
);

CREATE POLICY trial_balance_revisions_require_valid_session
ON public.trial_balance_revisions AS RESTRICTIVE FOR ALL TO tax_app
USING (public.app_current_user_id() IS NOT NULL)
WITH CHECK (public.app_current_user_id() IS NOT NULL);
CREATE POLICY trial_balance_dispositions_require_valid_session
ON public.trial_balance_dispositions AS RESTRICTIVE FOR ALL TO tax_app
USING (public.app_current_user_id() IS NOT NULL)
WITH CHECK (public.app_current_user_id() IS NOT NULL);
CREATE POLICY adjustment_groups_require_valid_session
ON public.adjustment_groups AS RESTRICTIVE FOR ALL TO tax_app
USING (public.app_current_user_id() IS NOT NULL)
WITH CHECK (public.app_current_user_id() IS NOT NULL);
CREATE POLICY adjustment_components_require_valid_session
ON public.adjustment_components AS RESTRICTIVE FOR ALL TO tax_app
USING (public.app_current_user_id() IS NOT NULL)
WITH CHECK (public.app_current_user_id() IS NOT NULL);
CREATE POLICY bre_assessments_require_valid_session
ON public.bre_assessments AS RESTRICTIVE FOR ALL TO tax_app
USING (public.app_current_user_id() IS NOT NULL)
WITH CHECK (public.app_current_user_id() IS NOT NULL);

REVOKE UPDATE ON public.engagements FROM tax_app;
GRANT UPDATE (
    name, updated_at, entity_name, entity_kind, group_status,
    period_start, period_end, currency, trial_balance_revision,
    created_by, created_at
) ON public.engagements TO tax_app;
GRANT INSERT (
    entity_name, entity_kind, group_status, period_start, period_end, currency
) ON public.engagements TO tax_app;

REVOKE ALL ON
    public.trial_balance_revisions,
    public.trial_balance_dispositions,
    public.adjustment_groups,
    public.adjustment_components,
    public.bre_assessments
FROM PUBLIC;
GRANT SELECT ON public.trial_balance_revisions TO tax_app;
GRANT INSERT (engagement_id, revision, source_csv, gst_basis, imported_by)
    ON public.trial_balance_revisions TO tax_app;
GRANT SELECT ON public.trial_balance_dispositions TO tax_app;
GRANT INSERT (revision_id, account_code, status, canonical_account, exclusion_reason)
    ON public.trial_balance_dispositions TO tax_app;
GRANT UPDATE (status, canonical_account, exclusion_reason, updated_at)
    ON public.trial_balance_dispositions TO tax_app;
GRANT SELECT ON public.adjustment_groups TO tax_app;
GRANT INSERT (
    engagement_id, key, dependency_key, dependency_revision, accepted_revision,
    management_accepted, review_state, created_by
) ON public.adjustment_groups TO tax_app;
GRANT UPDATE (
    dependency_key, dependency_revision, accepted_revision,
    management_accepted, review_state, updated_at
) ON public.adjustment_groups TO tax_app;
GRANT SELECT ON public.adjustment_components TO tax_app;
GRANT INSERT (
    group_id, key, position, kind, amount, direction, classification, origin,
    calculation_status, evidence_reference, disposal_type
) ON public.adjustment_components TO tax_app;
GRANT SELECT ON public.bre_assessments TO tax_app;
GRANT INSERT (
    engagement_id, rule_version, status, reasons, missing_fields, passive_ratio,
    aggregated_turnover, assessable_income, bre_passive_income,
    corporate_tax_entity_confirmed, aggregation_complete,
    passive_income_classification_complete, period_start, period_end,
    group_status, assessed_by
) ON public.bre_assessments TO tax_app;

GRANT CREATE ON SCHEMA public TO tax_security_owner;
ALTER FUNCTION public.app_can_write_engagement(uuid) OWNER TO tax_security_owner;
ALTER FUNCTION public.app_can_accept_management(uuid) OWNER TO tax_security_owner;
REVOKE CREATE ON SCHEMA public FROM tax_security_owner;

REVOKE ALL ON ALL FUNCTIONS IN SCHEMA public FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.app_can_write_engagement(uuid) TO tax_app;
GRANT EXECUTE ON FUNCTION public.app_can_accept_management(uuid) TO tax_app;
