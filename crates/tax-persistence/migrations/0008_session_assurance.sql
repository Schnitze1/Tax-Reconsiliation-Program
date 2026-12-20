-- Persist only verified assurance metadata. Password-only/test sessions leave
-- all three columns NULL and therefore cannot satisfy MFA-sensitive actions.
ALTER TABLE public.sessions
    ADD COLUMN amr jsonb,
    ADD COLUMN auth_time timestamptz,
    ADD COLUMN mfa_satisfied_at timestamptz;

ALTER TABLE public.sessions
    ADD CONSTRAINT sessions_amr_is_array
    CHECK (amr IS NULL OR jsonb_typeof(amr) = 'array'),
    ADD CONSTRAINT sessions_mfa_requires_verified_claims
    CHECK (
        mfa_satisfied_at IS NULL
        OR (amr IS NOT NULL AND auth_time IS NOT NULL)
    ),
    ADD CONSTRAINT sessions_mfa_not_before_auth_time
    CHECK (
        mfa_satisfied_at IS NULL
        OR auth_time IS NULL
        OR mfa_satisfied_at >= auth_time
    );

GRANT INSERT (amr, auth_time, mfa_satisfied_at) ON public.sessions TO tax_auth;
