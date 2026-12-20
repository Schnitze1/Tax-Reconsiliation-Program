# OIDC HTTP authentication

## Startup modes

`cargo run -p tax-api` now fails before opening a listener unless `AUTH_MODE` is explicitly configured:

- `AUTH_MODE=local-development` selects the original unauthenticated, in-memory demo. This is a deliberate local-only exception.
- `AUTH_MODE=oidc` builds the authenticated router and requires every OIDC/session setting below. Missing configuration, provider discovery failure, or database connection failure prevents startup.
- A missing or unknown `AUTH_MODE` is an error. There is no implicit unauthenticated fallback.

The existing `app(demo_state())` constructor remains only for the original local API integration tests. New authenticated coverage uses `authenticated_app`.

## Local Keycloak/PostgreSQL configuration

Start the existing services without removing their data:

```powershell
docker compose --env-file .env up -d --wait
```

Apply all SQL migrations with the explicit additive migration CLI. It bootstraps the base roles, grants database/schema privileges, and runs every migration on one connection under `SET ROLE tax_migrator`. It does not drop or reset a database or Docker volume:

```powershell
$env:TAX_MIGRATION_DATABASE_URL = 'postgres://tax_admin:tax_admin_dev_password@127.0.0.1:55432/tax_reconciliation'
cargo run -p tax-persistence --bin migrate
```

For the local authenticated financial demo, run the seed CLI after migrating. It creates the separate `tax_auth_local_login` and `tax_app_local_login` runtime roles, client/auditor organisations, preparer/auditor users, membership/grant records, and the demo engagement. It also creates OIDC identity links after fetching the current `alpha.mfa` and `alpha.tester` subject IDs through the Keycloak administrator API; installation-specific subject UUIDs are not hardcoded. The auditor's `alpha.tester` identity still needs MFA enrollment before MFA-sensitive actions. Runtime passwords in `.env.example` are local-only and are never used by the NOLOGIN base roles:

```powershell
cargo run -p tax-persistence --bin local_demo
```

Set the following environment for authenticated local HTTP operation. Authentication/session traffic and financial engagement traffic use separate pools and roles:

```powershell
$env:AUTH_MODE = 'oidc'
$env:TAX_AUTH_DATABASE_URL = 'postgres://tax_auth_local_login:tax_auth_local_only_password@127.0.0.1:55432/tax_reconciliation'
$env:TAX_ENGAGEMENT_DATABASE_URL = 'postgres://tax_app_local_login:tax_app_local_only_password@127.0.0.1:55432/tax_reconciliation'
$env:TAX_ENGAGEMENT_ID = '00000000-0000-4000-8000-000000000201'
$env:TAX_OIDC_ISSUER_URL = 'http://127.0.0.1:8081/realms/tax-reconciliation'
$env:TAX_OIDC_CLIENT_ID = 'tax-reconciliation-web'
$env:TAX_OIDC_REDIRECT_URL = 'http://127.0.0.1:8080/auth/callback'
$env:TAX_APP_URL = 'http://127.0.0.1:5173/'
$env:TAX_OIDC_FLOW_SECONDS = '600'
$env:TAX_SESSION_ABSOLUTE_SECONDS = '3600'
$env:TAX_SESSION_IDLE_SECONDS = '900'
$env:TAX_SESSION_COOKIE_INSECURE_LOOPBACK = 'true'
cargo run -p tax-api
```

All three engagement settings are mandatory in OIDC mode. Missing configuration, an invalid engagement UUID, provider discovery failure, or either database connection failure prevents startup. The explicit `local-development` mode does not require them and retains the original in-memory behavior.

`TAX_SESSION_COOKIE_INSECURE_LOOPBACK=true` is accepted only when both the application and callback URLs are loopback HTTP URLs. Omit it or set it to `false` to restore the default `Secure` cookie attribute. Outside loopback, issuer, callback, and application URLs must use HTTPS.

The Keycloak public client allows authorization-code flow with S256 PKCE. Direct-password grants remain disabled. The application callback is registered as `http://127.0.0.1:8080/auth/callback` (and the equivalent `localhost` URL); existing legacy callback registrations were retained for existing tests.

The `basic` default client scope supplies `auth_time`. The `tax-browser-mfa` flow configures `pwd` and `otp` authentication-execution references with a 600-second reference lifetime, and the supported `oidc-amr-mapper` emits those verified methods as multivalued ID-token AMR claims. Ordinary authorization requests use `max_age=600`; step-up requests use `max_age=0`. The application independently requires `otp` and an `auth_time` no more than 10 minutes old. ACR alone is never treated as MFA evidence.

## HTTP behavior

- Public: `GET /api/health`, `GET /auth/login`, `GET /auth/step-up`, and `GET /auth/callback`.
- Session required: `GET /auth/me`, `POST /auth/logout`, and every `/api/engagements/*` route.
- In OIDC mode, `/api/engagements/demo/*` uses the configured PostgreSQL engagement UUID and the validated session ID inserted into request extensions. Without that optional repository configuration, `authenticated_app` retains its original in-memory router for existing tests. `app(demo_state())` remains the unauthenticated local-demo constructor.
- State-changing engagement routes additionally require the current `x-csrf-token`; logout requires it too.
- `/auth/me` returns user/session IDs, absolute and idle expiry, AMR, `auth_time`, `mfa_satisfied_at`, and rotates then returns the current raw CSRF token. Only the CSRF hash is stored in PostgreSQL.
- `tax_session` is opaque, `HttpOnly`, `SameSite=Lax`, `Path=/`, and has a session-derived `Max-Age`. It is `Secure` by default and cleared with `Max-Age=0` on logout.
- `/auth/login` generates an independent 32-byte browser-binding secret for every flow and sets it as `oidc_browser` with `HttpOnly`, `SameSite=Lax`, `Path=/auth`, a flow-lifetime `Max-Age`, and `Secure` by default. PostgreSQL stores only its SHA-256 hash. The callback requires a matching cookie and clears it on success and ordinary failures. A missing or wrong cookie neither issues a session nor consumes the flow, so the initiating browser can still complete it.
- Duplicate `tax_session` values fail with the generic callback error before OIDC-flow consumption or session insertion/revocation. That retryable rejection preserves `oidc_browser`; removing the duplicate permits the legitimate callback and atomic session replacement. Authentication endpoints continue to reject duplicate session cookies.
- `GET /auth/step-up` uses the same PKCE, nonce, state, and initiating-browser binding as login but sends `max_age=0` to require fresh provider authentication.
- The callback resolves the pre-existing identity link before enforcing assurance. An unknown identity returns `identity_not_linked`; a linked password-only, missing-AMR, missing/stale-`auth_time`, or otherwise insufficient identity returns `mfa_required`. Neither path creates an application session.
- Every successful callback inserts the newly assured session and revokes any previous browser session in one database transaction. Step-up therefore needs the old session cookie but not its CSRF secret, and old/replacement sessions cannot both remain active.
- Adjustment-group creation and working-paper CSV export additionally require stored OTP AMR plus provider `auth_time` within 10 minutes. Stale assurance returns 403 `mfa_step_up_required` with `details.reauthentication_path` set to `/auth/step-up`; ordinary workspace and `/auth/me` remain available. Local `mfa_satisfied_at` is not accepted in place of provider `auth_time`.
- Auth responses use `Cache-Control: no-store`. Callback/provider errors return generic messages without authorization codes, state, tokens, browser-binding secrets, or provider error descriptions.
- Authenticated engagement responses, including the working-paper CSV, also use `Cache-Control: no-store` and `Vary: Cookie`.
- Credentialed CORS is emitted only for `http://127.0.0.1:5173` and `http://localhost:5173`; `content-type` and `x-csrf-token` are allowed request headers. No wildcard origin is used.

## Verification

```powershell
cargo test -p tax-api --test auth_api -- --nocapture
cargo test -p tax-api --test engagement_api
cargo test -p tax-api --test financial_api
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
```

The authenticated integration suite uses real Keycloak authorization-code+PKCE form login and isolated PostgreSQL test databases. It covers protected-route 401s, CSRF 403s and success, callback cookie attributes, `/auth/me` assurance metadata, protected engagement access, logout/revocation, callback replay rejection, unlinked identities, two-browser login-CSRF rejection followed by legitimate-browser completion, protected-response cache headers, and local credentialed CORS. It performs actual `alpha.mfa` TOTP enrollment and later OTP logins, proves OTP AMR plus fresh `auth_time`, and rejects linked password-only authentication without creating a session. The real step-up scenario ages only the test session's provider `auth_time`, confirms export/adjustment rejection with continuing workspace access, completes `max_age=0` TOTP reauthentication, verifies atomic old-session revocation and replacement, and succeeds at both sensitive actions with the new session. Session integration coverage rejects missing/wrong/stale assurance and invalid/revoked credentials without waiting. The suite does not use the direct-password grant as callback evidence. Only uniquely named test databases and roles are cleaned up by the harness; the main database and Docker volumes are not reset.

## Remaining authentication work

- Recent-MFA enforcement currently covers adjustment-group creation and working-paper CSV export only; no additional sensitive-action registry or organization-specific assurance policy is claimed.
- The current evidence covers TOTP AMR. No ACR/LoA requirement, alternative authenticator acceptance, or production identity-provider migration is claimed.
- The browser starts login and step-up through top-level navigation. The API callback sets the `HttpOnly` session cookie and redirects to the application; the browser then calls `/auth/me` with credentials and retains only the CSRF token and display metadata in application state. A fresh page load can restore the session without exposing or persisting the opaque session token in JavaScript.
- Step-up errors link to `/auth/step-up`; the successful callback returns to the application, which obtains the replacement session's newly rotated CSRF token through `/auth/me`.
- Existing local-demo, production deployment, secret-management, and authorization caveats remain unchanged.

## Windows Hello passkey design — approved design only, not implemented

**Status:** Multi-agent design review approved on 2026-12-12. This section records a design decision and mandatory acceptance gates; it is not evidence that WebAuthn works or that sensitive passkey access is enabled.

### Decisions

- Use Windows Hello on this PC through Keycloak WebAuthn as an alternative second factor after password authentication. Do not use passwordless login, application-owned credential storage, hardware keys, or production attestation changes.
- Restrict enrollment to the pre-authorized local `alpha.mfa` identity. Require immutable-subject binding and direct-link, API, cross-user, and replay restriction tests.
- Treat registration as setup only. A separate fresh login is mandatory before any application session or sensitive access is issued.
- Require user verification and platform attachment. Do not claim biometric use/storage, hardware-key support, or non-exportability.
- Accept `otp` and `webauthn` as members of the AMR array only with `auth_time` no more than 600 seconds old plus bounded clock-skew handling. Absent, malformed, stale, or future evidence fails closed. Real delayed-second-factor and reissued-token evidence is required before enabling sensitive access.
- Preserve PKCE, opaque sessions, CSRF controls, engagement grants, and PostgreSQL/RLS. Failed or cancelled ceremonies create no new or elevated session; any pre-existing session remains unchanged at its prior assurance level and gains no sensitive access.
- Provide plain-language Windows Hello and authenticator-app choices, explicit setup-versus-login messaging, deliberate retry/TOTP fallback, and sensitive-action resumption only after successful fresh authentication.

### Mandatory acceptance gates

1. Assurance tests accept fresh OTP and WebAuthn methods and reject absent, scalar/malformed, stale, future, or unsupported evidence.
2. Real Keycloak integration proves the exact AMR output, delayed-second-factor freshness, registration restriction, challenge single-use/expiry, RP-ID/origin/account binding, and replacement-session behavior.
3. Real Windows Hello proves registration, a separate fresh login, session restoration, sensitive export, cancellation/retry, and deliberate TOTP fallback. Software-authenticator evidence alone is insufficient.
4. Logs and acceptance artifacts contain no passwords, TOTP secrets/codes, usable tokens/challenges, or biometric data/assurances.
5. Docker/Keycloak environment availability is restored before integration. No environment failure is bypassed or represented as acceptance.

These gates remain closed until their evidence exists. The passkey path is not production-approved and does not remove any existing authentication or authorization requirement.
