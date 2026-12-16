#!/bin/bash
# Round-3 evidence probe for the Wave 5 plan review.
# Questions:
#   A. Can the non-superuser apply role that the plan defines apply the generated kernel units?
#   B. Which parts of the role profile are required (CREATE on the database, each membership, INHERIT)?
#   C. Does Apply Gate 2 (plpgsql_check_function) still report errors when a non-superuser runs it?
#   D. What is SYSTEM_USER under password auth and under trust?
# Method: scratch databases and scratch login roles only; all dropped at exit. Credentials stay in
# environment variables and are never printed.
set -u
REPO=/Users/s-a-c/Projects/s-a-c/PGaAF/main
export PGHOST=127.0.0.1 PGPORT=55432 PGSSLMODE=disable PGCONNECT_TIMEOUT=10
DBS=()
ROLES=()

eval "$(python3 - "$REPO/crates/conformance/src/lib.rs" <<'EOF'
import re, sys
from urllib.parse import unquote
t = open(sys.argv[1]).read()
m = re.search(r'DEFAULT_PRIMARY_DSN: &str =\s*"postgres://([^:/@]+):([^@]+)@', t)
u, p = unquote(m.group(1)), unquote(m.group(2))
assert "'" not in u and "'" not in p
print("export PGUSER='%s' PGPASSWORD='%s'" % (u, p))
EOF
)" || { echo "SETUP FAILED: could not read the admin DSN defaults"; exit 2; }
ADMUSER="$PGUSER"
WORK="$(mktemp -d /tmp/pgaaf-egm-r3/probe.XXXXXX)"

adm() { PGUSER="$ADMUSER" psql -X -w -q -v ON_ERROR_STOP=1 "$@"; }
asrole() { local u="$1"; shift; PGUSER="$u" PGPASSWORD="$ROLEPW" psql -X -w -q -v ON_ERROR_STOP=1 "$@"; }
cleanup() {
  for d in "${DBS[@]:-}"; do [ -n "$d" ] && adm -d postgres -c "DROP DATABASE IF EXISTS $d;" >/dev/null 2>&1; done
  for r in "${ROLES[@]:-}"; do [ -n "$r" ] && adm -d postgres -c "DROP ROLE IF EXISTS $r;" >/dev/null 2>&1; done
  echo "--- cleanup check: scratch databases left / scratch roles left (expect 0|0):"
  adm -d postgres -Atc "SELECT (SELECT count(*) FROM pg_database WHERE datname LIKE 'egm_r3_probe%')||'|'||(SELECT count(*) FROM pg_roles WHERE rolname LIKE 'egm_r3_apply%')" 2>&1
  rm -rf "$WORK"
}
trap cleanup EXIT
export ROLEPW; ROLEPW="$(openssl rand -hex 24)"

GATE1="SET LOCAL ROLE pgaaf_migration_owner; SELECT 'gate1 meta='||(SELECT count(*) FROM runtime.contract_metadata)||' real='||(SELECT count(*) FROM runtime.v_contract_realization); RESET ROLE;"
GATE2() { echo "SELECT 'gate2 $1 errors='||count(*) FROM (SELECT p.oid::regprocedure::text||': '||msg FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid=p.pronamespace JOIN pg_catalog.pg_language l ON l.oid=p.prolang CROSS JOIN LATERAL plpgsql_check_function(p.oid, fatal_errors => true) AS msg WHERE n.nspname IN ('runtime','$1') AND l.lanname='plpgsql' AND p.prorettype <> 'trigger'::regtype) q;"; }

bootstrap() {  # $1 = database name
  adm -d postgres -c "CREATE DATABASE $1;" || return 1
  # Wave4Env::start applies each file with one batch_execute (one implicit transaction). psql -f sends
  # statements one by one, where SET LOCAL ROLE is ignored with a warning. Wrap each file the same way.
  for f in 01_roles_and_extensions.sql 02_runtime_schema.sql; do
    { echo "BEGIN;"; echo "\\i $REPO/sql/kernel/$f"; echo "COMMIT;"; } > "$WORK/boot.sql"
    adm -d "$1" -f "$WORK/boot.sql" > "$WORK/boot.out" 2>&1 || { echo "bootstrap $f FAILED"; cat "$WORK/boot.out"; return 1; }
  done
}

apply_bundle() {  # $1 = role, $2 = database, $3 = bundle file, $4 = schema; prints verdict
  local sha; sha="$(shasum -a 256 "$REPO/sql/kernel/$3" | cut -d' ' -f1)"
  {
    echo "BEGIN;"; echo "\\i $REPO/sql/kernel/$3"; echo "$GATE1"; echo "$(GATE2 "$4")"
    echo "INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver) VALUES ('$sha','$4','3.0') ON CONFLICT (package_sha256) DO NOTHING;"
    echo "COMMIT;"
    echo "SELECT 'ledger rows for $4 = '||count(*) FROM runtime.schema_migrations WHERE schema_name='$4';"
  } > "$WORK/apply.sql"
  if asrole "$1" -d "$2" -f "$WORK/apply.sql" > "$WORK/apply.out" 2>&1; then
    echo "COMMITTED ($(grep -o 'gate1 meta=[0-9]* real=[0-9]*' "$WORK/apply.out") | $(grep -o "gate2 $4 errors=[0-9]*" "$WORK/apply.out") | $(grep -o 'ledger rows for [a-z0-9_]* = [0-9]*' "$WORK/apply.out"))"
  else
    echo "FAILED: $(grep -m1 -E 'ERROR|FATAL' "$WORK/apply.out" | sed -E 's#^.*/sql/kernel/##' | cut -c1-170)"
  fi
}

variant() {  # $1 = tag, $2 = role attributes after LOGIN PASSWORD, $3 = GRANT ... TO role list, $4 = 1 = grant CREATE on database
  local tag="$1" db="egm_r3_probe_$1" role="egm_r3_apply_$1"
  DBS+=("$db"); ROLES+=("$role")
  bootstrap "$db" || { echo "  $tag: bootstrap failed"; return; }
  adm -d postgres -c "CREATE ROLE $role LOGIN PASSWORD '$ROLEPW' $2;" -c "GRANT $3 TO $role;" || { echo "  $tag: role setup failed"; return; }
  [ "$4" = "1" ] && adm -d "$db" -c "GRANT CREATE ON DATABASE $db TO $role;"
  echo "  [$tag] CREATE ROLE ... LOGIN PASSWORD ... $2; GRANT $3; GRANT CREATE ON DATABASE: $4"
  # Ledger insert as the session role, without SET ROLE (what apply_compiled_sql_units does after RESET ROLE).
  if asrole "$role" -d "$db" -c "BEGIN; INSERT INTO runtime.schema_migrations (package_sha256, schema_name, forma_ir_ver) VALUES (repeat('a',64),'egm_probe','3.0'); ROLLBACK;" > "$WORK/ledger.out" 2>&1; then
    echo "      ledger INSERT as session role -> ok"
  else
    echo "      ledger INSERT as session role -> $(grep -m1 -E 'ERROR|FATAL' "$WORK/ledger.out" | cut -c1-150)"
  fi
  for spec in "03_ledgerdesk_reference.sql desk" "04_atelier_app.sql atelier" "05_b3zl_app.sql b3zl"; do
    set -- $spec
    echo "      $1 -> $(apply_bundle "$role" "$db" "$1" "$2")"
  done
}

echo "=== [1] Role-profile variants (each on a fresh scratch database) ==="
variant plan_profile          "NOSUPERUSER NOBYPASSRLS"      "pgaaf_migration_owner, pgaaf_kernel_exec" 1
variant plan_no_db_create     "NOSUPERUSER NOBYPASSRLS"      "pgaaf_migration_owner, pgaaf_kernel_exec" 0
variant plan_noinherit        "NOSUPERUSER NOBYPASSRLS NOINHERIT" "pgaaf_migration_owner, pgaaf_kernel_exec" 1
variant owner_only            "NOSUPERUSER NOBYPASSRLS"      "pgaaf_migration_owner" 1
variant exec_only             "NOSUPERUSER NOBYPASSRLS"      "pgaaf_kernel_exec" 1

echo "=== [2] Gate 2 as a non-superuser, on a deliberately broken SECURITY DEFINER routine owned by pgaaf_kernel_exec ==="
DB=egm_r3_probe_gate; ROLE=egm_r3_apply_gate; DBS+=("$DB"); ROLES+=("$ROLE")
bootstrap "$DB" && adm -d postgres -c "CREATE ROLE $ROLE LOGIN PASSWORD '$ROLEPW' NOSUPERUSER NOBYPASSRLS;" -c "GRANT pgaaf_migration_owner, pgaaf_kernel_exec TO $ROLE;" \
  && adm -d "$DB" -q -c "CREATE SCHEMA egm_probe_scratch AUTHORIZATION pgaaf_kernel_exec;" -c "SET ROLE pgaaf_kernel_exec;" \
     -c "CREATE FUNCTION egm_probe_scratch.egm_bad_cmd() RETURNS int LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, egm_probe_scratch AS \$\$ BEGIN RETURN no_such_table.no_such_col; END \$\$;" \
     -c "CREATE FUNCTION egm_probe_scratch.egm_bad_plain() RETURNS int LANGUAGE plpgsql AS \$\$ BEGIN RETURN other_missing.col; END \$\$;" -c "RESET ROLE;" \
  && echo "  broken routines created; egm_bad_cmd is SECURITY DEFINER, owner: $(adm -d "$DB" -Atc "SELECT pg_get_userbyid(proowner) FROM pg_proc WHERE proname='egm_bad_cmd'")" \
  && echo "  Gate 2 rows as the superuser: $(adm -d "$DB" -Atc "$(GATE2 egm_probe_scratch)")" \
  && echo "  Gate 2 rows as $ROLE: $(asrole "$ROLE" -d "$DB" -Atc "$(GATE2 egm_probe_scratch)")" \
  && echo "  Gate 2 detail as $ROLE:" \
  && asrole "$ROLE" -d "$DB" -Atc "SELECT p.oid::regprocedure::text||': '||msg FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid=p.pronamespace CROSS JOIN LATERAL plpgsql_check_function(p.oid, fatal_errors => true) AS msg WHERE n.nspname='egm_probe_scratch'" | cut -c1-150 | sed 's/^/      /'

echo "=== [3] SYSTEM_USER ==="
echo "  password auth over TCP as $ROLE:   $(asrole "$ROLE" -d "$DB" -Atc "SELECT coalesce(system_user,'<NULL>')")"
echo "  trust auth, container local socket: $(docker exec pgaaf-pg19-primary psql -U postgres -Atc "SELECT coalesce(system_user,'<NULL>')" 2>&1 | head -1)"
echo "  password_encryption on the harness: $(adm -d "$DB" -Atc "SHOW password_encryption")"
echo "=== end of probe ==="
