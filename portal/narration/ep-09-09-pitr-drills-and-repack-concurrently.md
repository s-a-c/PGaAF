# Episode 9: Automated PITR Drills and REPACK CONCURRENTLY

## Step 1: Capture durable commits on primary

The primary database runs with synchronous_commit enabled. Each returned timeline_id and lsn token marks durable WAL state. Readiness checks separate primary write health from standby replay lag.

## Step 2: Archive base backups and WAL segments

Scheduled archives store base backups and WAL segments before recovery drills run. Each drill restores into an isolated sandbox database. Backup credentials stay separate from gateway runtime roles.

## Step 3: Run the repeatable PITR drill lane

The local-ci.sh pitr lane starts docker-compose.pitr.yml. It replays WAL segments to a target LSN and checks schema state. The amcheck extension checks every B-tree index after recovery.

## Step 4: Check failover timeline promotion

Chaos drills promote a standby from timeline T to timeline T plus 1. Gateways fail closed whenever a client sends a stale client_tli value. Zero stale pre-promotion reads pass through the gateway.

## Step 5: Reclaim table bloat without write stalls

The dba-ops binary runs PostgreSQL 19 REPACK CONCURRENTLY inside maintenance windows. Operators check pgstattuple metrics before and after compaction. Direct operator connections require `sslmode=verify-full` and mTLS.
