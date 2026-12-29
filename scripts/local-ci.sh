#!/usr/bin/env bash
set -euo pipefail

# Local CI workflow mirroring `.github/workflows/ci.yml` (A1-A8, GUI Slint, Archify, Optional Seams).
# Runs lanes sequentially to prevent `target/` lock and Archify `extract/source-changed` contention.

usage() {
    cat <<'EOF'
Usage: scripts/local-ci.sh [OPTIONS]

Lanes (default: static, archify, gui-slint, pg19):
  static      Clippy (-D warnings), lib/bin unit tests, Forma drift check (3 apps + 3 dist dirs),
              static_dag_and_purity, and headless cargo-deny check.
  archify     Blocking Archify Rust structural/boundary gate (--fail-on warning).
  gui-slint   Isolated Slint clippy, headless Slint tests, and full 19-crate cargo-deny check.
  pg19        Two-node PG 19 conformance suites (tier1, tier2, waves 1-7, m8.1) with --test-threads=1.
  seams       Opt-in S-1014 optional adapter seams (Gate 4 & Gate 5) on PG 19 port 55434.
  postgis     Opt-in S-1029 isolated GPL-2.0+ PostGIS 3.7.1 seam (Gate 4 & Gate 5) on PG 19 port 55435.
  chaos       Dedicated 3-node PG 19 failover, 7-surface 503 chaos (ADR-061), and M9.1 PITR/repack/quota/offboard suite (ADR-064..067).
  pitr        Standalone M9.1 PITR backup/verify/drill, REPACK, quota, and offboarding suite (ADR-064..067) on PG 19 port 55452.
  release     DX2 dry-run release packaging: auditable binaries, CycloneDX 1.5 SBOM, SHA256SUMS,
              stripped-symbol & secret scan, and distroless OCI /healthz + /readyz probes (ADR-086..089).

Options:
  --fast                 Run static + archify lanes only (no Slint, no Docker/PG 19).
  --lane <name>          Run specific lane(s); repeatable (static|archify|gui-slint|pg19|seams|postgis|chaos|pitr|release).
  --with-seams           Append the opt-in seams lane to the default lanes.
  --manage-docker        Force docker compose up/down for PG 19 lanes even if ports are open.
  --fresh-docker         Reset PG 19 / seams Docker Compose volumes (down -v) before starting.
  -h, --help             Show this help message.
EOF
}

REPO_ROOT="$(git -C "$(dirname "$0")" rev-parse --show-toplevel 2>/dev/null || (cd "$(dirname "$0")/.." && pwd))"
cd "$REPO_ROOT"

if [ -d "$HOME/.cargo/bin" ] && [[ ":$PATH:" != *":$HOME/.cargo/bin:"* ]]; then
    export PATH="$HOME/.cargo/bin:$PATH"
fi

# Default PG 19 harness environment matching `.github/workflows/ci.yml`
export PGAAF_PG19_IMAGE="${PGAAF_PG19_IMAGE:-pgaaf/postgres19-plpgsql-check:19.0-2.11.1}"
export PGAAF_PG19_SEAMS_IMAGE="${PGAAF_PG19_SEAMS_IMAGE:-pgaaf/postgres19-seams:19.0-wave1}"
export PGAAF_PG19_POSTGIS_IMAGE="${PGAAF_PG19_POSTGIS_IMAGE:-pgaaf/postgres19-postgis:19.0-3.7.1}"
export PGAAF_PRIMARY_DSN="${PGAAF_PRIMARY_DSN:-postgres://postgres:pgaaf_test_pw@127.0.0.1:55432/postgres}"
export PGAAF_STANDBY_DSN="${PGAAF_STANDBY_DSN:-postgres://postgres:pgaaf_test_pw@127.0.0.1:55433/postgres}"
export PGAAF_SEAMS_DSN="${PGAAF_SEAMS_DSN:-postgres://postgres:pgaaf_test_pw@127.0.0.1:55434/postgres}"
export PGAAF_POSTGIS_DSN="${PGAAF_POSTGIS_DSN:-postgres://postgres:pgaaf_test_pw@127.0.0.1:55435/postgres}"
export PGAAF_CHAOS_PRIMARY_DSN="${PGAAF_CHAOS_PRIMARY_DSN:-postgres://postgres:pgaaf_test_pw@127.0.0.1:55442/postgres}"
export PGAAF_CHAOS_STANDBY1_DSN="${PGAAF_CHAOS_STANDBY1_DSN:-postgres://postgres:pgaaf_test_pw@127.0.0.1:55443/postgres}"
export PGAAF_CHAOS_STANDBY2_DSN="${PGAAF_CHAOS_STANDBY2_DSN:-postgres://postgres:pgaaf_test_pw@127.0.0.1:55444/postgres}"
export PGAAF_CHAOS_PRIMARY_CONTAINER="${PGAAF_CHAOS_PRIMARY_CONTAINER:-pgaaf-chaos-pg19-primary}"
export PGAAF_PITR_PRIMARY_DSN="${PGAAF_PITR_PRIMARY_DSN:-postgres://postgres:pgaaf_test_pw@127.0.0.1:55452/postgres}"
export PGAAF_GATEWAY_PASSWORD="${PGAAF_GATEWAY_PASSWORD:-pgaaf_gateway_ci_pw}"
export PGAAF_WORKER_PASSWORD="${PGAAF_WORKER_PASSWORD:-pgaaf_worker_ci_pw}"
export PGAAF_OPERATOR_PASSWORD="${PGAAF_OPERATOR_PASSWORD:-pgaaf_operator_ci_pw}"

OUT_DIR="$REPO_ROOT/target/local-ci"
mkdir -p "$OUT_DIR"
PITR_ARCHIVE_OWNED_DIR=""

SELECTED_LANES=()
WITH_SEAMS=0
MANAGE_DOCKER=0
FRESH_DOCKER=0
STARTED_PG19_COMPOSE=0
STARTED_SEAMS_COMPOSE=0
STARTED_POSTGIS_COMPOSE=0
STARTED_CHAOS_COMPOSE=0
STARTED_PITR_COMPOSE=0

while [ "$#" -gt 0 ]; do
    case "$1" in
        --fast)
            SELECTED_LANES=("static" "archify")
            shift
            ;;
        --lane)
            if [ "$#" -lt 2 ]; then
                echo "error: --lane requires an argument" >&2
                exit 2
            fi
            SELECTED_LANES+=("$2")
            shift 2
            ;;
        --with-seams)
            WITH_SEAMS=1
            shift
            ;;
        --manage-docker)
            MANAGE_DOCKER=1
            shift
            ;;
        --fresh-docker)
            FRESH_DOCKER=1
            MANAGE_DOCKER=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown option '$1'" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [ "${#SELECTED_LANES[@]}" -eq 0 ]; then
    SELECTED_LANES=("static" "archify" "gui-slint" "pg19")
    if [ "$WITH_SEAMS" -eq 1 ]; then
        SELECTED_LANES+=("seams")
    fi
elif [ "$WITH_SEAMS" -eq 1 ]; then
    SELECTED_LANES+=("seams")
fi

cleanup_docker() {
    if [ "$STARTED_PG19_COMPOSE" -eq 1 ]; then
        echo "[local-ci] Tearing down PG 19 primary/standby harness started by this run..."
        docker compose -f infra/pg19-harness/docker-compose.yml down -v >/dev/null 2>&1 || true
    fi
    if [ "$STARTED_SEAMS_COMPOSE" -eq 1 ]; then
        echo "[local-ci] Tearing down PG 19 optional seams container started by this run..."
        docker compose -f infra/pg19-harness/docker-compose.seams.yml down -v >/dev/null 2>&1 || true
    fi
    if [ "$STARTED_POSTGIS_COMPOSE" -eq 1 ]; then
        echo "[local-ci] Tearing down PG 19 isolated PostGIS container started by this run..."
        docker compose -f infra/pg19-harness/docker-compose.postgis.yml down -v >/dev/null 2>&1 || true
    fi
    if [ "$STARTED_CHAOS_COMPOSE" -eq 1 ]; then
        echo "[local-ci] Tearing down 3-node PG 19 chaos harness started by this run..."
        docker compose -f infra/pg19-harness/docker-compose.chaos.yml down -v >/dev/null 2>&1 || true
    fi
    if [ "$STARTED_PITR_COMPOSE" -eq 1 ]; then
        echo "[local-ci] Tearing down PG 19 PITR harness started by this run..."
        docker compose -f infra/pg19-harness/docker-compose.pitr.yml down -v >/dev/null 2>&1 || true
        if [ -n "$PITR_ARCHIVE_OWNED_DIR" ]; then
            rm -rf "$PITR_ARCHIVE_OWNED_DIR" >/dev/null 2>&1 || true
        fi
    fi
}
trap cleanup_docker EXIT

port_open() {
    local host="$1"
    local port="$2"
    if command -v pg_isready >/dev/null 2>&1; then
        pg_isready -h "$host" -p "$port" -U postgres >/dev/null 2>&1
    else
        (exec 3<>"/dev/tcp/$host/$port") >/dev/null 2>&1
    fi
}

pg19_uses_managed_compose() {
    local port="${PGAAF_PRIMARY_PORT:-55432}"
    case "$PGAAF_PRIMARY_DSN" in
        *"@127.0.0.1:${port}/"*|*"@localhost:${port}/"*) return 0 ;;
        *) return 1 ;;
    esac
}

pg19_credentials_match() {
    local port="${PGAAF_PRIMARY_PORT:-55432}"
    local pg_pw="${PGAAF_PG_PASSWORD:-pgaaf_test_pw}"
    local has_gateway=""
    if command -v psql >/dev/null 2>&1; then
        if pg19_uses_managed_compose; then
            psql "$PGAAF_PRIMARY_DSN" -Atc "SELECT 1" >/dev/null 2>&1 || return 1
            has_gateway="$(psql "$PGAAF_PRIMARY_DSN" -Atc "SELECT 1 FROM pg_roles WHERE rolname = 'pgaaf_gateway_role'" 2>/dev/null || true)"
        else
            PGPASSWORD="$pg_pw" psql -h 127.0.0.1 -p "$port" -U postgres -d postgres -Atc "SELECT 1" >/dev/null 2>&1 || return 1
            has_gateway="$(PGPASSWORD="$pg_pw" psql -h 127.0.0.1 -p "$port" -U postgres -d postgres -Atc "SELECT 1 FROM pg_roles WHERE rolname = 'pgaaf_gateway_role'" 2>/dev/null || true)"
        fi
        if [ "$has_gateway" = "1" ]; then
            PGPASSWORD="$PGAAF_GATEWAY_PASSWORD" psql -h 127.0.0.1 -p "$port" -U pgaaf_gateway_role -d postgres -Atc "SELECT 1" >/dev/null 2>&1 || return 1
        fi
        return 0
    fi

    if command -v docker >/dev/null 2>&1 && grep -qx 'pgaaf-pg19-primary' <<< "$(docker ps --format '{{.Names}}' 2>/dev/null || true)"; then
        docker exec -e "PGPASSWORD=$pg_pw" pgaaf-pg19-primary \
            psql -h 127.0.0.1 -p 5432 -U postgres -d postgres -Atc "SELECT 1" >/dev/null 2>&1 || return 1
        has_gateway="$(docker exec -e "PGPASSWORD=$pg_pw" pgaaf-pg19-primary \
            psql -h 127.0.0.1 -p 5432 -U postgres -d postgres -Atc "SELECT 1 FROM pg_roles WHERE rolname = 'pgaaf_gateway_role'" 2>/dev/null || true)"
        if [ "$has_gateway" = "1" ]; then
            docker exec -e "PGPASSWORD=$PGAAF_GATEWAY_PASSWORD" pgaaf-pg19-primary \
                psql -h 127.0.0.1 -p 5432 -U pgaaf_gateway_role -d postgres -Atc "SELECT 1" >/dev/null 2>&1 || return 1
        fi
    fi
    return 0
}

discover_archify_bin() {
    if [ -n "${ARCHIFY_BIN:-}" ] && [ -f "${ARCHIFY_BIN}" ]; then
        printf '%s\n' "$ARCHIFY_BIN"
        return 0
    fi
    local candidate
    for candidate in \
        "$HOME/.gemini/config/skills/archify/bin/archify.mjs" \
        "$HOME/.config/agents/skills/archify/bin/archify.mjs"; do
        if [ -f "$candidate" ]; then
            printf '%s\n' "$candidate"
            return 0
        fi
    done
    return 1
}

run_static_lane() {
    echo ">>> [static] cargo clippy --all-targets -- -D warnings"
    cargo clippy --all-targets -- -D warnings

    echo ">>> [static] cargo test --workspace --exclude pgaaf-conformance --exclude pgaaf-surface-desktop-slint --lib --bins --tests"
    cargo test --workspace --exclude pgaaf-conformance --exclude pgaaf-surface-desktop-slint --lib --bins --tests

    echo ">>> [static] forma check --drift (ledgerdesk, atelier, b3zl + 3 active dist dirs)"
    cargo run -p pgaaf-forma --bin forma -- check --drift \
        --manifest forma/ledgerdesk/forma.toml \
        --out forma/dist \
        --rust-out crates/decisions/ledgerdesk/src/generated/mod.rs \
        --sql-bundle-out sql/kernel/03_ledgerdesk_reference.sql
    cargo run -p pgaaf-forma --bin forma -- check --drift \
        --manifest forma/atelier/forma.toml \
        --out forma/dist \
        --rust-out crates/decisions/atelier/src/generated/mod.rs \
        --sql-bundle-out sql/kernel/04_atelier_app.sql
    cargo run -p pgaaf-forma --bin forma -- check --drift \
        --manifest forma/b3zl/forma.toml \
        --out forma/dist \
        --rust-out crates/decisions/b3zl/src/generated/mod.rs \
        --sql-bundle-out sql/kernel/05_b3zl_app.sql

    local dist_count
    dist_count="$(find forma/dist -mindepth 1 -maxdepth 1 -type d | wc -l | tr -d ' ')"
    if [ "$dist_count" -ne 3 ]; then
        echo "error: expected exactly 3 active forma/dist hash directories, found $dist_count" >&2
        return 1
    fi

    echo ">>> [static] cargo build --package pgaaf-bin-gateway --bin pgaaf-gateway && dx2_release_packaging"
    cargo build --package pgaaf-bin-gateway --bin pgaaf-gateway
    cargo test --package pgaaf-conformance --test dx2_release_packaging

    echo ">>> [static] cargo test --package pgaaf-conformance --test static_dag_and_purity"
    cargo test --package pgaaf-conformance --test static_dag_and_purity

    echo ">>> [static] cargo deny --exclude pgaaf-surface-desktop-slint check"
    cargo deny --exclude pgaaf-surface-desktop-slint check

    if [ "${CI:-}" != "true" ]; then
        local gui_changed=""
        gui_changed="$(
            {
                git diff --name-only origin/main...HEAD 2>/dev/null || true
                git status --porcelain 2>/dev/null | awk '{print $NF}'
            } | grep -E '^crates/(surfaces/desktop-slint|foundation)/' || true
        )"
        if [ -n "$gui_changed" ]; then
            echo ">>> [static] cargo test --package pgaaf-surface-desktop-slint (local GUI/foundation diff detected)"
            cargo test --package pgaaf-surface-desktop-slint
        fi
    fi

    if command -v shellcheck >/dev/null 2>&1; then
        echo ">>> [static] shellcheck -S warning scripts/*.sh infra/pg19-harness/*.sh"
        shellcheck -S warning scripts/*.sh infra/pg19-harness/*.sh
    elif [ "${CI:-}" = "true" ]; then
        echo "error: shellcheck is required in CI" >&2
        return 1
    fi

    echo ">>> [static] GitHub Actions workflow static guardrails"
    if command -v actionlint >/dev/null 2>&1; then
        actionlint
    fi
    python3 - <<'PY'
import glob, re, sys
bad = []
for path in sorted(glob.glob(".github/workflows/*.yml") + glob.glob(".github/workflows/*.yaml")):
    in_job_env = False
    env_indent = 0
    with open(path, encoding="utf-8") as fh:
        for lineno, line in enumerate(fh, 1):
            raw = line.rstrip("\r\n")
            stripped = raw.lstrip(" ")
            indent = len(raw) - len(stripped)
            if not stripped.strip() or stripped.startswith("#"):
                continue
            if re.match(r"^env:\s*$", stripped) and indent == 4:
                in_job_env = True
                env_indent = indent
                continue
            if in_job_env:
                if indent <= env_indent:
                    in_job_env = False
                elif re.search(r"\$\{\{\s*runner\.", line):
                    bad.append(f"{path}:{lineno}: runner.* context is invalid in job-level env:")
if bad:
    print("\n".join(bad), file=sys.stderr)
    sys.exit(1)
PY
}

run_archify_lane() {
    local archify_bin
    if ! archify_bin="$(discover_archify_bin)"; then
        echo "error: Archify CLI not found; set ARCHIFY_BIN=/path/to/archify.mjs" >&2
        return 1
    fi
    local archify_out="$OUT_DIR/archify-out"
    local archify_json="$OUT_DIR/archify-result.json"
    mkdir -p "$archify_out"

    echo ">>> [archify] node $archify_bin code-analysis check --fail-on warning"
    local rc=0
    node "$archify_bin" code-analysis check . \
        --language rust \
        --config archify.config.json \
        --baseline analysis-baseline.json \
        --fail-on warning \
        --out "$archify_out" \
        --json > "$archify_json" || rc=$?

    node -e '
        const fs = require("fs");
        const d = JSON.parse(fs.readFileSync(process.argv[1], "utf8"));
        const c = d.counts || {};
        console.log(
            `[archify] status=${d.status} findings=${c.findings} errors=${c.error} warnings=${c.warning} accepted=${c.accepted}`
        );
        const failing = (d.gate && d.gate.failing) || [];
        for (const f of failing) {
            console.error(`  FAIL ${f.id} (${f.code}): ${f.where} — ${f.message}`);
        }
    ' "$archify_json"

    return "$rc"
}

run_gui_slint_lane() {
    echo ">>> [gui-slint] cargo clippy -p pgaaf-surface-desktop-slint --all-targets -- -D warnings"
    cargo clippy -p pgaaf-surface-desktop-slint --all-targets -- -D warnings

    echo ">>> [gui-slint] cargo test --package pgaaf-surface-desktop-slint"
    cargo test --package pgaaf-surface-desktop-slint

    echo ">>> [gui-slint] cargo deny --config deny-gui.toml check -A license-exception-not-encountered (full 19-crate workspace)"
    cargo deny --config deny-gui.toml check -A license-exception-not-encountered
}

ensure_pg19_harness() {
    local primary_port="${PGAAF_PRIMARY_PORT:-55432}"
    local standby_port="${PGAAF_STANDBY_PORT:-55433}"

    if [ "$FRESH_DOCKER" -eq 1 ]; then
        echo ">>> [pg19] Resetting two-node PG 19 harness volumes (--fresh-docker)"
        docker compose -f infra/pg19-harness/docker-compose.yml down -v >/dev/null 2>&1 || true
        STARTED_PG19_COMPOSE=1
        docker compose -f infra/pg19-harness/docker-compose.yml up -d --wait || return $?
        return 0
    fi

    if [ "$MANAGE_DOCKER" -eq 0 ] && ! pg19_uses_managed_compose; then
        echo ">>> [pg19] Using caller-supplied PGAAF_PRIMARY_DSN; skipping local Docker Compose management"
        if command -v psql >/dev/null 2>&1 && ! psql "$PGAAF_PRIMARY_DSN" -Atc "SELECT 1" >/dev/null 2>&1; then
            echo "error: caller-supplied PGAAF_PRIMARY_DSN is unreachable or failed authentication" >&2
            return 1
        fi
        return 0
    fi

    if [ "$MANAGE_DOCKER" -eq 0 ] && port_open 127.0.0.1 "$primary_port" && port_open 127.0.0.1 "$standby_port"; then
        if pg19_credentials_match; then
            echo ">>> [pg19] Reusing healthy PG 19 primary ($primary_port) and standby ($standby_port)"
            return 0
        fi
        echo ">>> [pg19] Existing PG 19 harness failed credential check; resetting volumes via docker compose down -v"
        docker compose -f infra/pg19-harness/docker-compose.yml down -v >/dev/null 2>&1 || true
        STARTED_PG19_COMPOSE=1
        docker compose -f infra/pg19-harness/docker-compose.yml up -d --wait || return $?
        return 0
    fi

    echo ">>> [pg19] Starting two-node PG 19 harness via Docker Compose"
    STARTED_PG19_COMPOSE=1
    docker compose -f infra/pg19-harness/docker-compose.yml up -d --wait || return $?
    if ! pg19_credentials_match; then
        echo ">>> [pg19] Started PG 19 harness had stale volume credentials; resetting via docker compose down -v"
        docker compose -f infra/pg19-harness/docker-compose.yml down -v >/dev/null 2>&1 || true
        docker compose -f infra/pg19-harness/docker-compose.yml up -d --wait || return $?
    fi
}

run_pg19_lane() {
    echo ">>> [pg19] cargo build --package pgaaf-forma --bin forma && cargo build --package pgaaf-bin-cli --package pgaaf-bin-dba-ops"
    cargo build --package pgaaf-forma --bin forma
    cargo build --package pgaaf-bin-cli --package pgaaf-bin-dba-ops
    local suite
    for suite in \
        tier1_axioms \
        tier2_distributed \
        wave1_surfaces \
        wave2_surfaces \
        wave3_surfaces \
        wave4_consumer_apps \
        wave5_interactive_atelier \
        wave6_b3zl_and_atelier_ast \
        m8_1_self_upgrade_compat \
        dx1_scaffolding_and_tutorial \
        wave7_telemetry \
        wave7_dba_ops_inspect \
        wave7_dba_ops_partition \
        wave7_pool_and_breaker \
        m10_wave8_ux_sse_rex_kek \
        m11_mcp_tasks_and_completions; do
        echo ">>> [pg19] cargo test --package pgaaf-conformance --test $suite -- --test-threads=1"
        cargo test --package pgaaf-conformance --test "$suite" -- --test-threads=1
    done
}

ensure_seams_harness() {
    if [ "$FRESH_DOCKER" -eq 1 ]; then
        echo ">>> [seams] Resetting PG 19 optional seams container volumes (--fresh-docker)"
        docker compose -f infra/pg19-harness/docker-compose.seams.yml down -v >/dev/null 2>&1 || true
        STARTED_SEAMS_COMPOSE=1
        docker compose -f infra/pg19-harness/docker-compose.seams.yml up -d --wait || return $?
    elif [ "$MANAGE_DOCKER" -eq 0 ] && port_open 127.0.0.1 55434; then
        echo ">>> [seams] Reusing healthy PG 19 optional seams container (55434)"
    else
        echo ">>> [seams] Starting PG 19 optional seams container via Docker Compose"
        STARTED_SEAMS_COMPOSE=1
        docker compose -f infra/pg19-harness/docker-compose.seams.yml up -d --wait || return $?
    fi
}

run_seams_lane() {
    echo ">>> [seams] cargo build --package pgaaf-bin-dba-ops"
    cargo build --package pgaaf-bin-dba-ops
    echo ">>> [seams] cargo test --package pgaaf-conformance --test optional_seams -- --ignored --test-threads=1 --nocapture"
    cargo test --package pgaaf-conformance --test optional_seams -- --ignored --test-threads=1 --nocapture
}

ensure_postgis_images() {
    if ! docker image inspect "$PGAAF_PG19_IMAGE" >/dev/null 2>&1; then
        echo ">>> [postgis] Building Core PG 19 base image $PGAAF_PG19_IMAGE"
        docker build -f infra/pg19-harness/Dockerfile.pg19 \
            -t "$PGAAF_PG19_IMAGE" \
            infra/pg19-harness || return $?
    fi
    if ! docker image inspect "$PGAAF_PG19_POSTGIS_IMAGE" >/dev/null 2>&1; then
        echo ">>> [postgis] Building isolated PostGIS image $PGAAF_PG19_POSTGIS_IMAGE"
        docker build -f infra/pg19-harness/Dockerfile.pg19-postgis \
            --build-arg "PGAAF_BASE_IMAGE=${PGAAF_PG19_IMAGE}" \
            -t "$PGAAF_PG19_POSTGIS_IMAGE" \
            infra/pg19-harness || return $?
    fi
}

ensure_postgis_harness() {
    ensure_postgis_images || return $?
    if [ "$FRESH_DOCKER" -eq 1 ]; then
        echo ">>> [postgis] Resetting PG 19 isolated PostGIS container volumes (--fresh-docker)"
        docker compose -f infra/pg19-harness/docker-compose.postgis.yml down -v >/dev/null 2>&1 || true
        STARTED_POSTGIS_COMPOSE=1
        docker compose -f infra/pg19-harness/docker-compose.postgis.yml up -d --wait || return $?
    elif [ "$MANAGE_DOCKER" -eq 0 ] && port_open 127.0.0.1 55435; then
        echo ">>> [postgis] Reusing healthy PG 19 isolated PostGIS container (55435)"
    else
        echo ">>> [postgis] Starting PG 19 isolated PostGIS container via Docker Compose"
        STARTED_POSTGIS_COMPOSE=1
        docker compose -f infra/pg19-harness/docker-compose.postgis.yml up -d --wait || return $?
    fi
}

run_postgis_lane() {
    echo ">>> [postgis] cargo build --package pgaaf-bin-dba-ops"
    cargo build --package pgaaf-bin-dba-ops
    echo ">>> [postgis] cargo test --package pgaaf-conformance --test optional_postgis -- --ignored --test-threads=1 --nocapture"
    cargo test --package pgaaf-conformance --test optional_postgis -- --ignored --test-threads=1 --nocapture
}

ensure_pitr_harness() {
    echo ">>> [pitr] Starting fresh PG 19 PITR harness via Docker Compose"
    docker compose -f infra/pg19-harness/docker-compose.pitr.yml down -v >/dev/null 2>&1 || true
    if [ -n "${PGAAF_PITR_ARCHIVE_DIR:-}" ]; then
        mkdir -p "$PGAAF_PITR_ARCHIVE_DIR"
        PITR_ARCHIVE_OWNED_DIR="$(mktemp -d "$PGAAF_PITR_ARCHIVE_DIR/run.XXXXXX")"
    else
        PITR_ARCHIVE_OWNED_DIR="$(mktemp -d "$OUT_DIR/pitr-wal-archive.XXXXXX")"
    fi
    export PGAAF_PITR_ARCHIVE_DIR="$PITR_ARCHIVE_OWNED_DIR"
    chmod 0777 "$PGAAF_PITR_ARCHIVE_DIR"
    STARTED_PITR_COMPOSE=1
    docker compose -f infra/pg19-harness/docker-compose.pitr.yml up -d --wait
}

run_pitr_lane() {
    echo ">>> [pitr] cargo build --package pgaaf-bin-dba-ops"
    cargo build --package pgaaf-bin-dba-ops
    echo ">>> [pitr] cargo test --package pgaaf-conformance --test m9_1_pitr_repack_quota_offboard -- --test-threads=1 --nocapture"
    cargo test --package pgaaf-conformance --test m9_1_pitr_repack_quota_offboard -- --test-threads=1 --nocapture
}

ensure_chaos_harness() {
    echo ">>> [chaos] Starting fresh 3-node PG 19 chaos harness via Docker Compose"
    docker compose -f infra/pg19-harness/docker-compose.chaos.yml down -v >/dev/null 2>&1 || true
    STARTED_CHAOS_COMPOSE=1
    docker compose -f infra/pg19-harness/docker-compose.chaos.yml up -d --wait
}

run_chaos_lane() {
    echo ">>> [chaos] cargo build --package pgaaf-bin-dba-ops"
    cargo build --package pgaaf-bin-dba-ops
    echo ">>> [chaos] cargo test --package pgaaf-conformance --test wave7_ops_failover_telemetry -- --test-threads=1 --nocapture"
    cargo test --package pgaaf-conformance --test wave7_ops_failover_telemetry -- --test-threads=1 --nocapture
    run_pitr_lane
}

run_release_lane() {
    echo ">>> [release] bash scripts/release-package.sh --dry-run --out-dir $OUT_DIR/release-dry-run"
    bash scripts/release-package.sh --dry-run --out-dir "$OUT_DIR/release-dry-run"
}

run_lane_body() {
    case "$1" in
        static)    run_static_lane ;;
        archify)   run_archify_lane ;;
        gui-slint) run_gui_slint_lane ;;
        pg19)      run_pg19_lane ;;
        seams)     run_seams_lane ;;
        postgis)   run_postgis_lane ;;
        chaos)     run_chaos_lane ;;
        pitr)      run_pitr_lane ;;
        release)   run_release_lane ;;
        *)
            echo "error: unknown lane '$1' (expected: static|archify|gui-slint|pg19|seams|postgis|chaos|pitr|release)" >&2
            return 2
            ;;
    esac
}

LANE_NAMES=()
LANE_STATUS=()
LANE_SECS=()
OVERALL_RC=0
TOTAL_START="$(date +%s)"

for lane in "${SELECTED_LANES[@]}"; do
    start_ts="$(date +%s)"
    rc=0
    case "$lane" in
        static|archify|gui-slint|pg19|seams|postgis|chaos|pitr|release) ;;
        *)
            echo "error: unknown lane '$lane' (expected: static|archify|gui-slint|pg19|seams|postgis|chaos|pitr|release)" >&2
            exit 2
            ;;
    esac

    if [ "$lane" = "pg19" ]; then
        ensure_pg19_harness || rc=$?
    elif [ "$lane" = "seams" ]; then
        ensure_seams_harness || rc=$?
    elif [ "$lane" = "postgis" ]; then
        ensure_postgis_harness || rc=$?
    elif [ "$lane" = "chaos" ]; then
        ensure_chaos_harness || rc=$?
        if [ "$rc" -eq 0 ]; then
            ensure_pitr_harness || rc=$?
        fi
    elif [ "$lane" = "pitr" ]; then
        ensure_pitr_harness || rc=$?
    fi

    if [ "$rc" -eq 0 ]; then
        # Disable errexit in parent while running lane in a strict subshell so every
        # intermediate failing command aborts the lane immediately and propagates its exit code.
        set +e
        (
            set -euo pipefail
            run_lane_body "$lane"
        )
        rc=$?
        set -e
    fi
    end_ts="$(date +%s)"
    elapsed="$((end_ts - start_ts))"
    LANE_NAMES+=("$lane")
    LANE_SECS+=("$elapsed")
    if [ "$rc" -eq 0 ]; then
        LANE_STATUS+=("PASS")
    else
        LANE_STATUS+=("FAIL($rc)")
        OVERALL_RC=1
    fi
done

TOTAL_ELAPSED="$(( $(date +%s) - TOTAL_START ))"

echo ""
echo "================ LOCAL CI SUMMARY ================"
printf "%-12s | %-10s | %s\n" "LANE" "STATUS" "DURATION"
printf "%-12s-+-%-10s-+-%s\n" "------------" "----------" "--------"
idx=0
while [ "$idx" -lt "${#LANE_NAMES[@]}" ]; do
    printf "%-12s | %-10s | %ss\n" "${LANE_NAMES[$idx]}" "${LANE_STATUS[$idx]}" "${LANE_SECS[$idx]}"
    idx="$((idx + 1))"
done
printf "%-12s-+-%-10s-+-%s\n" "------------" "----------" "--------"
if [ "$OVERALL_RC" -eq 0 ]; then
    printf "%-12s | %-10s | %ss\n" "TOTAL" "PASS" "$TOTAL_ELAPSED"
    ran_static=0
    ran_archify=0
    for l in "${LANE_NAMES[@]}"; do
        [ "$l" = "static" ] && ran_static=1
        [ "$l" = "archify" ] && ran_archify=1
    done
    if [ "$ran_static" -eq 1 ] && [ "$ran_archify" -eq 1 ] && [ -z "$(git status --porcelain 2>/dev/null)" ]; then
        git rev-parse HEAD > "$OUT_DIR/last-fast-pass.sha" 2>/dev/null || true
    fi
else
    printf "%-12s | %-10s | %ss\n" "TOTAL" "FAIL" "$TOTAL_ELAPSED"
fi
echo "=================================================="

exit "$OVERALL_RC"
