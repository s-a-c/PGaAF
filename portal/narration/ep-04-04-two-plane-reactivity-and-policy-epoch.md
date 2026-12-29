# Episode 4: Two-Plane Reactivity and Policy Epoch Eviction

## Step 1: Emit signals only after commit

PostgreSQL 19 sends pg_notify payloads only after commit succeeds. It exposes new runtime.outbox rows at that same commit point. Rolled-back transactions never leak phantom events.

## Step 2: Coalesce Plane 1 invalidation bursts

CoalescedEventStream folds rapid invalidations inside a 50 millisecond window. It tracks SseBackfillCursor so reconnecting clients catch up safely. Plane 2 client sync stays deferred under Rejection Gate 2.

## Step 3: Deliver durable effects on Plane 3

The pgaaf_outbox_worker role claims rows with FOR UPDATE SKIP LOCKED. It reads zero non-outbox user tables. The worker runs with NOSUPERUSER and NOBYPASSRLS.

## Step 4: Evict revoked streams immediately

When an operator increments runtime.principal_bindings.policy_epoch, PostgreSQL notifies pgaaf_policy_epoch. The gateway runs match_eviction_epoch against active streams. Stale SSE and MCP streams stop with SQLSTATE P0004.

## Step 5: Update Web, MCP, and Rex panes

Clients reconnect with SseBackfillCursor or refresh discover_surface metadata. Rex terminal panes receive OSC 7501 and OSC 7577 updates. Unauthorized tenants never observe cross-tenant payloads.
