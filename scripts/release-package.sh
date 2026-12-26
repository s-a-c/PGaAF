#!/usr/bin/env bash
set -euo pipefail

# Deterministic DX2 release packaging, SBOM generation, secret/symbol scanning,
# and local OCI distroless healthcheck verification (ADR-086..089).

usage() {
    cat <<'EOF'
Usage: scripts/release-package.sh [OPTIONS]

Options:
  --dry-run            Build and verify locally without signing or publishing (default).
  --publish            Mark run mode as release build (signing/upload still handled by release.yml).
  --require-auditable  Fail closed if cargo-auditable is missing from PATH (enforced in CI).
  --version <ver>      Release version label (default: workspace version from Cargo.toml).
  --target <triple>    Rust target triple (default: host rustc target triple).
  --out-dir <dir>      Output directory (default: target/release-artifacts).
  --skip-oci           Skip building and probing local OCI distroless runtime images.
  --include-desktop    Also package isolated A8 pgaaf-desktop GUI archive and SBOM.
  --desktop-only       Package only the isolated A8 pgaaf-desktop GUI archive and SBOM.
  -h, --help           Show this help message.
EOF
}

REPO_ROOT="$(git -C "$(dirname "$0")" rev-parse --show-toplevel 2>/dev/null || (cd "$(dirname "$0")/.." && pwd))"
cd "$REPO_ROOT"

if [ -d "$HOME/.cargo/bin" ] && [[ ":$PATH:" != *":$HOME/.cargo/bin:"* ]]; then
    export PATH="$HOME/.cargo/bin:$PATH"
fi

DRY_RUN=1
REQUIRE_AUDITABLE=0
SKIP_OCI=0
INCLUDE_DESKTOP=0
DESKTOP_ONLY=0
VERSION=""
TARGET=""
OUT_DIR="$REPO_ROOT/target/release-artifacts"

require_arg() {
    if [ "$1" -lt 2 ]; then
        echo "error: option '$2' requires an argument" >&2
        usage >&2
        exit 2
    fi
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --dry-run)
            DRY_RUN=1
            shift
            ;;
        --publish)
            DRY_RUN=0
            shift
            ;;
        --require-auditable)
            REQUIRE_AUDITABLE=1
            shift
            ;;
        --version)
            require_arg "$#" "$1"
            VERSION="$2"
            shift 2
            ;;
        --target)
            require_arg "$#" "$1"
            TARGET="$2"
            shift 2
            ;;
        --out-dir)
            require_arg "$#" "$1"
            OUT_DIR="$2"
            shift 2
            ;;
        --skip-oci)
            SKIP_OCI=1
            shift
            ;;
        --include-desktop)
            INCLUDE_DESKTOP=1
            shift
            ;;
        --desktop-only)
            DESKTOP_ONLY=1
            INCLUDE_DESKTOP=1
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

if [ -z "$VERSION" ]; then
    VERSION="$(python3 -c '
import tomllib
data = tomllib.load(open("Cargo.toml", "rb"))
print(data["workspace"]["package"]["version"])
')"
fi

if [ -z "$TARGET" ]; then
    TARGET="$(rustc -vV | awk '/^host:/ { print $2 }')"
fi

if [ -z "${SOURCE_DATE_EPOCH:-}" ]; then
    SOURCE_DATE_EPOCH="$(git log -1 --format=%ct 2>/dev/null || echo 0)"
fi
export SOURCE_DATE_EPOCH

mkdir -p "$OUT_DIR"
STAGE_DIR="$(mktemp -d "$OUT_DIR/.stage.XXXXXX")"
VERIFY_PG=""
VERIFY_GW=""
VERIFY_WK=""

cleanup() {
    rm -rf "$STAGE_DIR"
    if [ -n "$VERIFY_GW" ]; then
        docker rm -f "$VERIFY_GW" >/dev/null 2>&1 || true
    fi
    if [ -n "$VERIFY_WK" ]; then
        docker rm -f "$VERIFY_WK" >/dev/null 2>&1 || true
    fi
    if [ -n "$VERIFY_PG" ]; then
        docker rm -f "$VERIFY_PG" >/dev/null 2>&1 || true
    fi
}
trap cleanup EXIT

cargo_release_build() {
    if command -v cargo-auditable >/dev/null 2>&1; then
        cargo auditable build --release --locked --target "$TARGET" "$@"
    elif [ "$REQUIRE_AUDITABLE" -eq 1 ]; then
        echo "error: cargo-auditable is required (--require-auditable)" >&2
        return 1
    else
        echo "[release-package] warning: cargo-auditable not on PATH; host build skipped .dep-v0 embedding (OCI build enforces cargo-auditable)"
        cargo build --release --locked --target "$TARGET" "$@"
    fi
}

check_no_debug_symbols() {
    python3 - "$@" <<'PY'
import shutil, subprocess, sys

for path in sys.argv[1:]:
    if shutil.which("readelf"):
        out = subprocess.check_output(["readelf", "-S", path], text=True, stderr=subprocess.STDOUT)
        for sec in (".debug_info", ".debug_line", ".debug_abbrev"):
            if sec in out:
                sys.stderr.write(f"error: unstripped ELF debug section {sec} found in {path}\n")
                raise SystemExit(1)
    elif shutil.which("otool"):
        out = subprocess.check_output(["otool", "-l", path], text=True, stderr=subprocess.STDOUT)
        if "segname __DWARF" in out:
            sys.stderr.write(f"error: unstripped Mach-O __DWARF segment found in {path}\n")
            raise SystemExit(1)
    else:
        sys.stderr.write(f"warning: neither readelf nor otool available to inspect {path}\n")
print(f"debug-symbol check passed for {len(sys.argv) - 1} binary(s)")
PY
}

create_reproducible_tar() {
    local archive_path="$1"
    local root_name="$2"
    local src_dir="$3"
    python3 - "$archive_path" "$root_name" "$src_dir" "$SOURCE_DATE_EPOCH" <<'PY'
import gzip, os, sys, tarfile
from pathlib import Path

archive_path = Path(sys.argv[1])
root_name = sys.argv[2]
src_dir = Path(sys.argv[3])
mtime = int(sys.argv[4])

entries = sorted(p for p in src_dir.rglob("*") if p.is_file())
with open(archive_path, "wb") as raw:
    with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=mtime) as gz:
        with tarfile.open(fileobj=gz, mode="w") as tf:
            for item in entries:
                rel = item.relative_to(src_dir).as_posix()
                info = tf.gettarinfo(str(item), arcname=f"{root_name}/{rel}")
                info.uid = 0
                info.gid = 0
                info.uname = ""
                info.gname = ""
                info.mtime = mtime
                info.mode = 0o755 if os.access(item, os.X_OK) else 0o644
                with open(item, "rb") as fh:
                    tf.addfile(info, fh)
print(f"packaged {archive_path} ({len(entries)} files)")
PY
}

scan_no_secrets() {
    python3 - "$@" <<'PY'
import sys, tarfile
from pathlib import Path

FORBIDDEN = [
    b"pgaaf_test_pw",
    b"pgaaf_gateway_ci_pw",
    b"pgaaf_worker_ci_pw",
    b"pgaaf_operator_ci_pw",
    b"BEGIN PRIVATE KEY",
    b"BEGIN RSA PRIVATE KEY",
    b"ghp_",
    b"gho_",
    b"AKIA",
]

def check_bytes(label: str, data: bytes) -> list[str]:
    return [f"{label}: leaked marker {tok.decode('ascii', errors='replace')}" for tok in FORBIDDEN if tok in data]

hits: list[str] = []
for raw_path in sys.argv[1:]:
    p = Path(raw_path)
    if p.suffixes[-2:] == [".tar", ".gz"]:
        with tarfile.open(p, "r:gz") as tf:
            for member in tf.getmembers():
                if member.isfile():
                    fh = tf.extractfile(member)
                    if fh is not None:
                        hits.extend(check_bytes(f"{p.name}:{member.name}", fh.read()))
    elif p.is_file():
        hits.extend(check_bytes(p.name, p.read_bytes()))

if hits:
    sys.stderr.write("error: secret scan detected forbidden markers:\n")
    for h in hits:
        sys.stderr.write(f"  - {h}\n")
    raise SystemExit(1)
print(f"secret scan passed for {len(sys.argv) - 1} artifact(s)")
PY
}

verify_elf_auditable_section() {
    local image="$1"
    local container_name="pgaaf-audit-extract-$$"
    local extracted="$STAGE_DIR/pgaaf-gateway.oci"
    docker create --name "$container_name" "$image" >/dev/null
    docker cp "$container_name:/usr/local/bin/pgaaf-gateway" "$extracted"
    docker rm "$container_name" >/dev/null

    python3 - "$image" "$extracted" <<'PY'
import json, struct, sys, zlib
from pathlib import Path

label = sys.argv[1]
data = Path(sys.argv[2]).read_bytes()
if data[:4] != b"\x7fELF" or data[4] != 2 or data[5] != 1:
    sys.stderr.write(f"error: expected 64-bit little-endian ELF binary from {label}\n")
    raise SystemExit(1)

e_shoff = struct.unpack_from("<Q", data, 40)[0]
e_shentsize = struct.unpack_from("<H", data, 58)[0]
e_shnum = struct.unpack_from("<H", data, 60)[0]
e_shstrndx = struct.unpack_from("<H", data, 62)[0]

def section_header(idx: int) -> tuple:
    off = e_shoff + idx * e_shentsize
    return struct.unpack_from("<IIQQQQIIQQ", data, off)

shstr = section_header(e_shstrndx)
shstr_data = data[shstr[4]:shstr[4] + shstr[5]]

def section_name(name_off: int) -> str:
    end = shstr_data.index(b"\x00", name_off)
    return shstr_data[name_off:end].decode("utf-8", errors="replace")

found = None
for i in range(e_shnum):
    hdr = section_header(i)
    name = section_name(hdr[0])
    if name == ".dep-v0":
        found = data[hdr[4]:hdr[4] + hdr[5]]
    elif name in (".debug_info", ".debug_line", ".debug_abbrev"):
        sys.stderr.write(f"error: unstripped ELF section {name} inside {label}\n")
        raise SystemExit(1)

if found is None:
    sys.stderr.write(f"error: missing cargo-auditable .dep-v0 ELF section in {label}\n")
    raise SystemExit(1)

doc = json.loads(zlib.decompress(found).decode("utf-8"))
packages = doc.get("packages", [])
if not packages:
    sys.stderr.write(f"error: .dep-v0 metadata contained zero packages in {label}\n")
    raise SystemExit(1)
print(f"cargo-auditable .dep-v0 verified in {label} ({len(packages)} packages, stripped)")
PY
}

verify_oci_images() {
    local gw_image="pgaaf/gateway:dry-run"
    local wk_image="pgaaf/outbox-worker:dry-run"
    local pg_image="${PGAAF_PG19_IMAGE:-pgaaf/postgres19-plpgsql-check:19.0-2.11.1}"
    local rev
    rev="$(git rev-parse HEAD 2>/dev/null || echo unknown)"
    local created
    created="$(python3 -c 'import datetime,sys; print(datetime.datetime.fromtimestamp(int(sys.argv[1]), tz=datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"))' "$SOURCE_DATE_EPOCH")"

    echo ">>> [release-package] Building distroless OCI images ($gw_image, $wk_image)"
    docker buildx build --load \
        -f infra/oci/Dockerfile.gateway \
        --build-arg "SOURCE_DATE_EPOCH=$SOURCE_DATE_EPOCH" \
        --build-arg "VERSION=$VERSION" \
        --build-arg "REVISION=$rev" \
        --build-arg "CREATED=$created" \
        -t "$gw_image" \
        .
    docker buildx build --load \
        -f infra/oci/Dockerfile.outbox-worker \
        --build-arg "SOURCE_DATE_EPOCH=$SOURCE_DATE_EPOCH" \
        --build-arg "VERSION=$VERSION" \
        --build-arg "REVISION=$rev" \
        --build-arg "CREATED=$created" \
        -t "$wk_image" \
        .

    echo ">>> [release-package] Checking non-root UID 65532 and shell absence"
    local img user
    for img in "$gw_image" "$wk_image"; do
        user="$(docker image inspect --format '{{.Config.User}}' "$img")"
        if [ "$user" != "65532:65532" ] && [ "$user" != "65532" ]; then
            echo "error: expected non-root user 65532:65532 on $img, got '$user'" >&2
            return 1
        fi
        if docker run --rm --entrypoint /bin/sh "$img" -c "exit 0" >/dev/null 2>&1; then
            echo "error: unexpected /bin/sh present inside distroless image $img" >&2
            return 1
        fi
        verify_elf_auditable_section "$img"
    done

    if ! docker image inspect "$pg_image" >/dev/null 2>&1; then
        echo ">>> [release-package] Building Core PG 19 image $pg_image for OCI healthcheck test"
        docker build -f infra/pg19-harness/Dockerfile.pg19 -t "$pg_image" infra/pg19-harness
    fi

    echo ">>> [release-package] Verifying live OCI /healthz, /readyz, and native Docker HEALTHCHECK"
    VERIFY_PG="pgaaf-dx2-pg-$$"
    VERIFY_GW="pgaaf-dx2-gw-$$"
    VERIFY_WK="pgaaf-dx2-wk-$$"
    local pg_pw pg_port env_file
    pg_pw="$(python3 -c 'import secrets; print(secrets.token_hex(16))')"
    env_file="$STAGE_DIR/bootstrap.env"

    docker run -d --name "$VERIFY_PG" \
        -p 127.0.0.1::5432 \
        -p 127.0.0.1::8080 \
        -p 127.0.0.1::8081 \
        -e "POSTGRES_PASSWORD=$pg_pw" \
        "$pg_image" \
        -c shared_preload_libraries=pg_stat_statements >/dev/null

    local tries=0
    until docker exec "$VERIFY_PG" pg_isready -U postgres >/dev/null 2>&1; do
        tries=$((tries + 1))
        if [ "$tries" -ge 30 ]; then
            echo "error: ephemeral PG 19 failed to become ready" >&2
            return 1
        fi
        sleep 1
    done

    pg_port="$(docker port "$VERIFY_PG" 5432/tcp | head -n 1 | awk -F: '{print $NF}')"
    "$BIN_DIR/dba-ops" dev-bootstrap \
        --admin-dsn "postgres://postgres:${pg_pw}@127.0.0.1:${pg_port}/postgres" \
        --target-db postgres \
        --sql-dir sql/kernel \
        --env-out "$env_file" >/dev/null

    local gw_pw wk_pw
    read_env_value() {
        python3 -c '
import shlex, sys
prefix = sys.argv[2] + "="
for line in open(sys.argv[1], encoding="utf-8"):
    if line.startswith(prefix):
        print(shlex.split(line.split("=", 1)[1])[0])
        break
' "$1" "$2"
    }
    gw_pw="$(read_env_value "$env_file" "PGAAF_GATEWAY_PASSWORD")"
    wk_pw="$(read_env_value "$env_file" "PGAAF_WORKER_PASSWORD")"
    if [ -z "$gw_pw" ] || [ -z "$wk_pw" ] || [ "$wk_pw" = "PGAAF_WORKER_PASSWORD" ] || [ "$gw_pw" = "PGAAF_GATEWAY_PASSWORD" ]; then
        echo "error: failed to extract generated role passwords from dev-bootstrap env file" >&2
        return 1
    fi

    docker run -d --name "$VERIFY_GW" --network "container:${VERIFY_PG}" \
        -e "PGAAF_BIND_ADDR=0.0.0.0:8080" \
        -e "PGAAF_PRIMARY_DSN=postgres://pgaaf_gateway_role:${gw_pw}@127.0.0.1:5432/postgres" \
        -e "PGAAF_JWKS_URL=http://127.0.0.1:1/jwks" \
        -e "PGAAF_OAUTH_ISSUER=https://issuer.local" \
        "$gw_image" >/dev/null

    docker run -d --name "$VERIFY_WK" --network "container:${VERIFY_PG}" \
        -e "PGAAF_HEALTH_BIND=0.0.0.0:8081" \
        -e "PGAAF_WORKER_DSN=postgres://pgaaf_outbox_worker:${wk_pw}@127.0.0.1:5432/postgres" \
        "$wk_image" >/dev/null

    local gw_port wk_port
    gw_port="$(docker port "$VERIFY_PG" 8080/tcp | head -n 1 | awk -F: '{print $NF}')"
    wk_port="$(docker port "$VERIFY_PG" 8081/tcp | head -n 1 | awk -F: '{print $NF}')"

    local ok_gw=0 ok_wk=0
    for _ in $(seq 1 30); do
        if [ "$ok_gw" -eq 0 ] \
            && curl -fsS "http://127.0.0.1:${gw_port}/healthz" >/dev/null 2>&1 \
            && curl -fsS "http://127.0.0.1:${gw_port}/readyz" >/dev/null 2>&1; then
            ok_gw=1
        fi
        if [ "$ok_wk" -eq 0 ] \
            && curl -fsS "http://127.0.0.1:${wk_port}/healthz" >/dev/null 2>&1 \
            && curl -fsS "http://127.0.0.1:${wk_port}/readyz" >/dev/null 2>&1; then
            ok_wk=1
        fi
        if [ "$ok_gw" -eq 1 ] && [ "$ok_wk" -eq 1 ]; then
            break
        fi
        sleep 1
    done

    if [ "$ok_gw" -ne 1 ]; then
        echo "error: gateway OCI /healthz or /readyz did not return 200" >&2
        docker logs "$VERIFY_GW" >&2 || true
        return 1
    fi
    if [ "$ok_wk" -ne 1 ]; then
        echo "error: worker OCI /healthz or /readyz did not return 200" >&2
        docker logs "$VERIFY_WK" >&2 || true
        return 1
    fi

    docker exec "$VERIFY_GW" /usr/local/bin/pgaaf-gateway healthcheck --url http://127.0.0.1:8080/readyz
    docker exec "$VERIFY_WK" /usr/local/bin/pgaaf-gateway healthcheck --url http://127.0.0.1:8081/readyz

    local gw_health wk_health
    for _ in $(seq 1 30); do
        gw_health="$(docker inspect --format '{{.State.Health.Status}}' "$VERIFY_GW")"
        wk_health="$(docker inspect --format '{{.State.Health.Status}}' "$VERIFY_WK")"
        if [ "$gw_health" = "healthy" ] && [ "$wk_health" = "healthy" ]; then
            break
        fi
        sleep 1
    done
    if [ "$gw_health" != "healthy" ] || [ "$wk_health" != "healthy" ]; then
        echo "error: Docker HEALTHCHECK status mismatch (gateway=$gw_health worker=$wk_health)" >&2
        return 1
    fi
    echo ">>> [release-package] OCI healthcheck verification passed (gateway=healthy, worker=healthy)"
}

BIN_DIR="$REPO_ROOT/target/$TARGET/release"
ARTIFACTS=()

if [ "$DESKTOP_ONLY" -eq 0 ]; then
    echo ">>> [release-package] Building headless release binaries (version=$VERSION target=$TARGET dry_run=$DRY_RUN)"
    cargo_release_build \
        --package pgaaf-bin-cli --bin pgaaf \
        --package pgaaf-bin-gateway --bin pgaaf-gateway \
        --package pgaaf-bin-dba-ops --bin dba-ops \
        --package pgaaf-forma --bin forma

    HEADLESS_ROOT="pgaaf-headless-${VERSION}-${TARGET}"
    HEADLESS_STAGE="$STAGE_DIR/$HEADLESS_ROOT"
    mkdir -p "$HEADLESS_STAGE/bin"

    for bin_name in pgaaf pgaaf-gateway dba-ops forma; do
        cp "$BIN_DIR/$bin_name" "$HEADLESS_STAGE/bin/$bin_name"
        chmod 0755 "$HEADLESS_STAGE/bin/$bin_name"
    done
    cp LICENSE-MIT LICENSE-APACHE "$HEADLESS_STAGE/"

    check_no_debug_symbols \
        "$HEADLESS_STAGE/bin/pgaaf" \
        "$HEADLESS_STAGE/bin/pgaaf-gateway" \
        "$HEADLESS_STAGE/bin/dba-ops" \
        "$HEADLESS_STAGE/bin/forma"

    HEADLESS_SBOM="$OUT_DIR/${HEADLESS_ROOT}.cdx.json"
    python3 scripts/generate-sbom.py \
        --partition headless \
        --version "$VERSION" \
        --target "$TARGET" \
        --source-date-epoch "$SOURCE_DATE_EPOCH" \
        --output "$HEADLESS_SBOM" \
        --notices-out "$HEADLESS_STAGE/THIRD-PARTY-NOTICES.txt"

    HEADLESS_ARCHIVE="$OUT_DIR/${HEADLESS_ROOT}.tar.gz"
    create_reproducible_tar "$HEADLESS_ARCHIVE" "$HEADLESS_ROOT" "$HEADLESS_STAGE"
    ARTIFACTS+=("$HEADLESS_ARCHIVE" "$HEADLESS_SBOM")
fi

if [ "$INCLUDE_DESKTOP" -eq 1 ]; then
    echo ">>> [release-package] Building isolated A8 pgaaf-desktop release binary"
    cargo_release_build --package pgaaf-surface-desktop-slint --bin pgaaf-desktop
    DESKTOP_ROOT="pgaaf-desktop-${VERSION}-${TARGET}"
    DESKTOP_STAGE="$STAGE_DIR/$DESKTOP_ROOT"
    mkdir -p "$DESKTOP_STAGE/bin"
    cp "$BIN_DIR/pgaaf-desktop" "$DESKTOP_STAGE/bin/pgaaf-desktop"
    chmod 0755 "$DESKTOP_STAGE/bin/pgaaf-desktop"
    cp LICENSE-MIT LICENSE-APACHE "$DESKTOP_STAGE/"
    check_no_debug_symbols "$DESKTOP_STAGE/bin/pgaaf-desktop"
    DESKTOP_SBOM="$OUT_DIR/${DESKTOP_ROOT}.cdx.json"
    python3 scripts/generate-sbom.py \
        --partition desktop \
        --version "$VERSION" \
        --target "$TARGET" \
        --source-date-epoch "$SOURCE_DATE_EPOCH" \
        --output "$DESKTOP_SBOM" \
        --notices-out "$DESKTOP_STAGE/THIRD-PARTY-NOTICES.txt"
    DESKTOP_ARCHIVE="$OUT_DIR/${DESKTOP_ROOT}.tar.gz"
    create_reproducible_tar "$DESKTOP_ARCHIVE" "$DESKTOP_ROOT" "$DESKTOP_STAGE"
    ARTIFACTS+=("$DESKTOP_ARCHIVE" "$DESKTOP_SBOM")
fi

CHECKSUMS_FILE="$OUT_DIR/SHA256SUMS-${TARGET}.txt"
(
    cd "$OUT_DIR"
    if command -v sha256sum >/dev/null 2>&1; then
        for a in "${ARTIFACTS[@]}"; do basename "$a"; done | sort | xargs sha256sum > "$(basename "$CHECKSUMS_FILE")"
        sha256sum -c "$(basename "$CHECKSUMS_FILE")"
    else
        for a in "${ARTIFACTS[@]}"; do basename "$a"; done | sort | xargs shasum -a 256 > "$(basename "$CHECKSUMS_FILE")"
        shasum -a 256 -c "$(basename "$CHECKSUMS_FILE")"
    fi
)
ARTIFACTS+=("$CHECKSUMS_FILE")

scan_no_secrets "${ARTIFACTS[@]}"

if [ "$SKIP_OCI" -eq 0 ] && [ "$DESKTOP_ONLY" -eq 0 ]; then
    verify_oci_images
fi

echo ">>> [release-package] PASS (version=$VERSION target=$TARGET artifacts=${#ARTIFACTS[@]})"
