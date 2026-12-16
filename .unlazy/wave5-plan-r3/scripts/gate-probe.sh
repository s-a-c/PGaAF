#!/bin/bash
# Round-3 gate: re-measure the PostgreSQL 19 role facts the Wave 5 plan text relies on.
#
# SIDE EFFECTS, local harness only: runs the two stored probes against the container pgaaf-pg19-primary.
# Each probe creates scratch databases (egm_r3_probe_*, egm_r3_ro) and scratch roles (egm_r3_apply_*),
# and drops them at exit. Nothing else is written. The admin credential is read from the conformance
# defaults into environment variables at run time and is never printed (see scripts/pgprobe.sh).
# Transcripts of this run are written to evidence/gate-run/. Prints one success-only marker.
set -u
SCOPE="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$SCOPE/evidence/gate-run"
mkdir -p "$OUT"
fail=0
bad() { echo "probe gate: $*"; fail=1; }

docker ps --filter name=pgaaf-pg19-primary --format '{{.Status}}' | grep -q -E 'Up' \
  || { echo "probe gate: the harness container pgaaf-pg19-primary is not running"; exit 1; }

bash "$SCOPE/scripts/pgprobe.sh" > "$OUT/pg-probe.txt" 2>&1 || bad "pgprobe.sh exited non-zero (see evidence/gate-run/pg-probe.txt)"
bash "$SCOPE/scripts/pg-readonly.sh" > "$OUT/pg-readonly.txt" 2>&1 || bad "pg-readonly.sh exited non-zero (see evidence/gate-run/pg-readonly.txt)"
P="$OUT/pg-probe.txt"; R="$OUT/pg-readonly.txt"

# count FILE STRING EXPECTED WHY : FILE must hold STRING exactly EXPECTED times (fixed string).
count() {
  local n; n="$(grep -c -F -- "$2" "$1")"
  [ "$n" -eq "$3" ] || bad "$(basename "$1") holds "$2" ${n} times, expected $3 ($4)"
}
# need FILE LINE WHY : FILE must hold LINE as a whole line (fixed string).
need() { grep -q -x -F -- "$2" "$1" || bad "$(basename "$1") lacks the line: $2 ($3)"; }

# A. The plan profile plus GRANT CREATE ON DATABASE applies all three kernel bundles.
count "$P" "-> COMMITTED" 3 "only the plan profile with the grant commits"
count "$P" "-> FAILED" 12 "the four other profiles fail three bundles each"
count "$P" "  [plan_profile] CREATE ROLE" 1 "one plan-profile variant"
count "$P" "permission denied for database egm_r3_probe_plan_no_db_create" 3 "each bundle fails without CREATE on the database"
count "$P" "permission denied for schema desk" 1 "NOINHERIT fails the GRANT USAGE of bundle 03"
count "$P" "permission denied for schema atelier" 1 "NOINHERIT fails the GRANT USAGE of bundle 04"
count "$P" "permission denied for schema b3zl" 1 "NOINHERIT fails the GRANT USAGE of bundle 05"
need "$P" "      ledger INSERT as session role -> ERROR:  permission denied for schema runtime" "NOINHERIT fails the ledger insert"
count "$P" 'permission denied to set role "pgaaf_kernel_exec"' 3 "one owner role is not enough"
count "$P" 'must be able to SET ROLE "pgaaf_migration_owner"' 3 "the other owner role alone is not enough"
need "$P" "      ledger INSERT as session role -> ERROR:  permission denied for table schema_migrations" "the ledger insert needs the owner privileges"
need "$P" "      03_ledgerdesk_reference.sql -> COMMITTED (gate1 meta=7 real=7 | gate2 desk errors=0 | ledger rows for desk = 1)" "bundle 03 commits with gate 1 at 7"
need "$P" "      04_atelier_app.sql -> COMMITTED (gate1 meta=18 real=18 | gate2 atelier errors=0 | ledger rows for atelier = 1)" "bundle 04 commits with gate 1 at 18"
need "$P" "      05_b3zl_app.sql -> COMMITTED (gate1 meta=28 real=28 | gate2 b3zl errors=0 | ledger rows for b3zl = 1)" "bundle 05 commits with gate 1 at 28"

# B. Apply Gate 2 as the non-superuser sees what the superuser sees.
need "$P" "  Gate 2 rows as the superuser: gate2 egm_probe_scratch errors=6" "gate 2 control"
need "$P" "  Gate 2 rows as egm_r3_apply_gate: gate2 egm_probe_scratch errors=6" "gate 2 as the non-superuser"
count "$P" "gate2 egm_probe_scratch errors=" 2 "exactly two gate 2 counts"

# C. SYSTEM_USER by authentication method.
need "$P" "  password auth over TCP as egm_r3_apply_gate:   scram-sha-256:egm_r3_apply_gate" "password auth over TCP"
need "$P" "  trust auth, container local socket: <NULL>" "trust auth gives NULL"

# D. The read-only transaction of execute_query.
need "$R" "  REJECTED  WITH d AS (INSERT INTO t VALUES (1) RETURNING *) SELECT * FROM d  =>  ERROR:  cannot execute SELECT in a read-only transaction" "a data-modifying CTE is rejected"
need "$R" "  REJECTED  SELECT 1 INTO t2  =>  ERROR:  cannot execute SELECT INTO in a read-only transaction" "SELECT INTO is rejected"
need "$R" "  REJECTED  SELECT * FROM t FOR UPDATE  =>  ERROR:  cannot execute SELECT FOR UPDATE in a read-only transaction" "FOR UPDATE is rejected"
need "$R" "  ALLOWED   SELECT count(*) FROM t" "a plain read is allowed"
count "$R" "  REJECTED " 4 "four statements rejected in a read-only transaction"
count "$R" "  ALLOWED " 2 "two plain reads allowed"

# E. Cleanup.
need "$P" "0|0" "pgprobe.sh must leave no scratch database or role"
need "$R" "--- cleanup check (scratch DB left, expect 0): 0" "pg-readonly.sh must leave no scratch database"

# F. The transcript must not carry a credential. The probes never print one; this is the backstop.
# Same three shapes the citation gate scans for: an assigned literal, a DSN with a password, PGPASSWORD.
if grep -q -E "PASSWORD ?= ?[\"'][^\"'\$<%]|postgres(ql)?://[^:/@ ]+:[^@ ]+@|PGPASSWORD=[\"'][^\"'\$<%]" "$P" "$R"; then
  bad "a probe transcript may hold a credential"
fi
# The backstop must be able to fail. The planted value is assembled at run time, so that no
# password-shaped literal is stored in this file (the citation gate scans the whole directory for them).
planted="PG"; planted="${planted}PASSWORD=\"ab"; planted="${planted}c123\""
if ! printf '%s\n' "$planted" | grep -q -E "PASSWORD ?= ?[\"'][^\"'\$<%]|postgres(ql)?://[^:/@ ]+:[^@ ]+@|PGPASSWORD=[\"'][^\"'\$<%]"; then
  bad "negative control failed: the credential backstop does not flag a planted value"
fi

if [ "$fail" -ne 0 ]; then echo "probe gate failed"; exit 1; fi
echo "probe gate passed: plan profile plus GRANT CREATE ON DATABASE commits 03/04/05 (gate 1 at 7/18/28), four other profiles fail as stated, gate 2 equal at 6 rows, SYSTEM_USER scram-sha-256 under password auth and NULL under trust, 4 writes rejected in a read-only transaction, scratch objects dropped"
