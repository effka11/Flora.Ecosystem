# Numeric TTL — green fixture

Every line below states a canonical value, or names a concept without a TTL phrase.

UpstreamContext TTL ≤ 30 s; read-only data plane.
UpstreamContext (`aud=web-upstream`, TTL ≤30 s).
UpstreamContext (`aud=web-upstream`, TTL <= 30 s).
RenderContext TTL ≤ 60 s; session CSRF не входит.
RenderContext остаётся ≤60 s.
RenderContext TTL remains ≤60 s.
form_token TTL 30 min default / 60 min Gov long-form.
form_token TTL 30 min (60 Gov long-form), single-use.
`form_token` TTL — 30/60 min.
`bridge_ticket`: 128-bit random, TTL ≤60 s, single-use.
Internal routes — short-lived service JWT (EdDSA, TTL ≤5 min).
Internal routes — short-lived service-JWT (TTL ≤ 5 min).
clock skew ±60 s.
Replay within 10 min returns cached result; idempotency record TTL = 10 min replay window.

Prose that only names a concept, and derived values, stay clean:

UpstreamContext разрешает только `GET`/`HEAD`/`OPTIONS` в route scope.
UpstreamContext keyring: overlap ≥ TTL + 60 s; cache ≤ 60 s.
RenderContext carries a standalone form-scoped single-use token.
`form_token` — standalone signed token; TTL независим от `RenderContext`.
`bridge_ticket` проходит через `ReplayStore` (atomic `SET NX PX`).
`clock skew` без значения остаётся прозой.
