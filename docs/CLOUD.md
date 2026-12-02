# Cloud backend (P5)

TypeScript on Node 22 (type stripping, no build step), PostgreSQL.

| Area | Implementation | Verified how |
|---|---|---|
| Stripe webhook | `src/stripe.ts`: `t=`/`v1=` header, HMAC-SHA256 over `"{t}.{raw body}"`, constant-time compare against every v1, 5-minute tolerance, unknown entries accepted, v0 ignored | Scheme read on docs.stripe.com (P5; some details from the fetcher's page summary, see below); tests for valid, multiple v1, forged, wrong secret, tampered body, stale timestamp, zero tolerance, malformed headers |
| Idempotency | processing is idempotent by payment intent; event id recorded after processing (a crash in between is safe) | duplicate event and duplicate Event object tests, memory and Postgres |
| Licensing | 125-bit keys (unbiased alphabet), stored as salted hashes; Ed25519 tokens bound to a client-side salted device hash; 3 activations default (C3); self-service deactivation; offline validation in `crates/license` | TS↔Rust test vector `fixtures/license/test-vector-1`; activation limit enforced under a row lock (Postgres test) |
| Refunds | full refund → revoked; partial refund (Stripe's `charge.refunded` also fires for partial refunds) → flagged for owner review | tests |
| Revocation | signed, strictly monotonic list; new version only when the set changes (persisted) | tests + Rust monotonic/rollback test |
| Profile packs | `src/publish.ts`: pack signature + signed manifest, monotonic versions | tests (domains do not cross) |
| Telemetry | opt-in (`consent: true`), strict schema (no free text, no extra fields), salted device hash only; aggregates released only with ≥ k distinct devices | tests |
| Rig Ladder | equivalence only with ≥ N machines per side, matched game/settings/resolution, quality within tolerance, rendered FPS only; otherwise "faster than before; not directly comparable" | tests |
| Admin | CLI only (`scripts/admin.ts`); no admin HTTP surface | — |
| Observability | JSON logs without keys, e-mails or IPs; `/healthz` | — |
| Deployment | `Dockerfile`, `docker-compose.yml` | written, not built (U-P5-3) |

Stripe facts from the page summary rather than verbatim text: the v1/v0
semantics, the signed-payload construction and the 5-minute default
tolerance (U-P5-1). Stripe object field names used (`payment_intent`,
`payment_status`, `customer_details.email`, `amount`, `amount_refunded`) are
from memory (U-P5-2).

Not built: e-mail delivery (outbox only; no provider chosen), Stripe
Checkout session creation (owner config), staged rollout/kill-switch
publishing endpoints (the signing pieces exist), tax handling (F2.7).
