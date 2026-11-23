# Numeric TTL — red fixture

Every line below contradicts a canonical value; the trailing comment names the expected rule.

UpstreamContext TTL ≤ 60 s. <!-- expect: numeric-upstream-context -->
RenderContext TTL ≤ 30 s. <!-- expect: numeric-render-context -->
`bridge_ticket` TTL ≤ 30 s; single-use. <!-- expect: numeric-bridge-ticket -->
Internal routes — short-lived service JWT (EdDSA, TTL ≤ 10 min). <!-- expect: numeric-service-jwt -->
clock skew ±30 s. <!-- expect: numeric-clock-skew -->
Replay within 30 min returns cached result. <!-- expect: numeric-form-idempotency -->
form_token TTL 60 s; single-use. <!-- expect: numeric-form-token -->
form_token TTL 30 min default; anonymous Gov long-form form. <!-- expect: numeric-form-token-gov-60m -->
