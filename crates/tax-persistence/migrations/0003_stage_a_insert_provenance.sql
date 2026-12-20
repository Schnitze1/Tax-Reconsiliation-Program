-- Complete Stage A INSERT provenance hardening. Application connections may
-- supply content and lifecycle fields, while IDs and creation timestamps must
-- come from the existing database defaults.

REVOKE INSERT ON public.engagements FROM tax_app;
GRANT INSERT (client_organisation_id, name, created_by, updated_at)
ON public.engagements TO tax_app;

REVOKE INSERT ON public.engagement_grants FROM tax_app;
GRANT INSERT (
    engagement_id,
    auditor_organisation_id,
    valid_from,
    valid_until,
    revoked_at,
    created_by,
    updated_at
)
ON public.engagement_grants TO tax_app;
