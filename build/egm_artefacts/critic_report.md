# Stage 7 — Critic Review Report (`FeatureRange` Lines 1–206)

**Target:** `docs/05-architecture/0530-wave7-production-ops-failover-and-telemetry-decisions.md`

## Hostile Design Critic (`egm-design`)

1. **[Blocker]** `dba-ops partition` role contradiction violates `A2` and PG 19 `DETACH PARTITION CONCURRENTLY` semantics: `pgaaf_direct_operator` is read-only; `partition rollover|detach` must run under `pgaaf_migration_owner` (`detach` non-transactional), while `inspect` and read-only `partition status` run under `pgaaf_direct_operator`.
2. **[Blocker]** Unspecified primary failover cutover and split-brain fencing in 3-node chaos harness (`stop/fence pg19-primary` before `pg_promote()` on `standby-1`, primary endpoint cutover, and `standby-2` timeline-divergence quarantine/fencing).
3. **[Blocker]** Underspecified `BoundedManager` semaphore scope (`C_global` primary vs standby partitioning), `Weak<Pool>` to prevent `Pool -> Manager -> Registry -> Pool` leak, bounded eviction, and missing `B3` numeric budgets (`acquire_timeout = 500ms`, `WAIT FOR LSN TIMEOUT = 250ms`, token-bucket capacity/refill).
4. **[Major]** Explicitly state `BEFORE UPDATE OR DELETE FOR EACH ROW` + `BEFORE TRUNCATE FOR EACH STATEMENT` (`ENABLE ALWAYS`, per `0514` §5) on Fact Ledger leaf partitions, plus non-transactional `DETACH PARTITION CONCURRENTLY`, no-`DEFAULT`-partition check, and `PENDING DETACH` `FINALIZE` recovery.
5. **[Major]** Strengthen `dba-ops inspect` pre-flight to `current_user = 'pgaaf_direct_operator' AND session_user = 'pgaaf_direct_operator'` (anti-`SET ROLE` spoof), add default `statement_timeout`/`lock_timeout`, and fail closed cleanly if `pg_stat_statements` is not preloaded (`55000`).
6. **[Major]** Lock admin `/metrics` default bind to `127.0.0.1:<port>`, fail-open no-op when `OTEL_EXPORTER_OTLP_ENDPOINT` is unset, bounded drop-on-full `BatchSpanProcessor`, feature-gated `telemetry-otlp` so `dba-ops` stays lean, and bounded `app_db` allowlist.
7. **[Nit]** Fix Section 10 TOC anchor and add a concise per-surface `503` chaos assertion contract.

## Structural Validator (`egm-structural`)

1. **[Major]** Align `## Detailed Implementation Plan` to `## 10. Detailed Implementation Plan` and TOC anchor `#10-detailed-implementation-plan` (Wait: note `/egm-review` Step 3 also matches `## Detailed Implementation Plan` — verify heading symmetry!).
2. **[Nit]** Add `10.1`–`10.5` subsections to TOC for symmetry with `4.1`–`4.5`.
3. **[Nit]** Standardize decision ID casing (`Q1`–`Q6` or `q1`–`q6`).

## Style Auditor (`egm-style`, FeatureRange & DetailedRange)

1. **[Major]** Remove contradictory `"lock-free"` on line 215.
2. **[Major]** Replace `"prove"` / `"Proves"` with `"verify"` / `"Verifies"`.
3. **[Major]** Calibrate `"never block writers"` to `"do not block concurrent DML writers"`.
4. **[Major]** Calibrate runbook lines 244 & 246: replace `"stabilizes"` with measurable two-scrape check, and replace `"pgaaf_pool_wait_ms{outcome=\"timeout\"} returns to zero"` with `pgaaf_pool_wait_ms_count{outcome="timeout"}` rate/delta check.
5. **[Nit]** Define or trim `"deep"`, standardize `"expired"` vs `"cold"` partitions, calibrate `"best on every axis"` where ties exist, remove filler words (`lean`, `real`, `cleanly`, `exact`).
