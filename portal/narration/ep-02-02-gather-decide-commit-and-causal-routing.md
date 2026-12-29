# Episode 2: Gather-Decide-Commit and Causal Routing

## Step 1: Check caller identity and session context

The gateway checks the OAuth 2.1 bearer token with JWKS keys. It sets app.tenant_id, app.instance_id, and app.principal_id inside the transaction. Local set_config clears every context value when the transaction commits or rolls back.

## Step 2: Gather snapshot outside write locks

Strata reads the DecisionSlice snapshot from PostgreSQL 19. It holds zero row locks while domain logic runs. Read queries never change state or emit outbox events.

## Step 3: Run pure Decide logic

The decision crate evaluates domain rules over typed inputs. It returns new facts and precondition proofs with zero database calls. Rejected commands return SQLSTATE P0001 with zero rollback round trips.

## Step 4: Commit with idempotency and row locks

Commit checks the SHA-256 request digest in runtime.command_idempotency. It locks aggregate heads in ascending key order, appends facts, and writes runtime.outbox. A changed payload hash raises SQLSTATE P0010. A stale ledger_seq raises SQLSTATE P0009.

## Step 5: Route follow-up reads with timeline and LSN

The command receipt returns timeline_id and lsn. Streaming standbys run WAIT FOR LSN with a bounded timeout and NO_THROW. If client_tli differs from server_tli, the gateway routes the read to primary.
