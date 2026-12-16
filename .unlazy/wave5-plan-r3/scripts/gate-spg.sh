#!/bin/bash
# Round-3 gate: re-measure the sqlparser 0.53.0 facts the Wave 5 plan text relies on.
#
# Runs the scratch probe stored with the evidence (.unlazy/wave5-plan-r3/evidence/spg, sqlparser = "=0.53.0",
# edition 2024 like crates/forma). Offline. Build output goes to a target directory outside the repository.
# Transcripts of this run are written to evidence/gate-run/. Prints one success-only marker.
set -u
SCOPE="$(cd "$(dirname "$0")/.." && pwd)"
MAN="$SCOPE/evidence/spg/Cargo.toml"
TARGET="${SPG_TARGET_DIR:-/tmp/pgaaf-egm-r3/spg-gate-target}"
OUT="$SCOPE/evidence/gate-run"
mkdir -p "$OUT"
fail=0
bad() { echo "spg gate: $*"; fail=1; }

# cargo sits in ~/.cargo/bin on this workstation and is not on every inherited PATH.
CARGO_BIN="$(command -v cargo 2>/dev/null || true)"
[ -n "$CARGO_BIN" ] || CARGO_BIN="$HOME/.cargo/bin/cargo"
RUSTC_BIN="$(command -v rustc 2>/dev/null || true)"
[ -n "$RUSTC_BIN" ] || RUSTC_BIN="$HOME/.cargo/bin/rustc"
[ -x "$CARGO_BIN" ] || { echo "spg gate: cargo not found"; exit 1; }

# Only the probe binary is built. The E0716 control binary is meant not to compile.
"$CARGO_BIN" run --offline -q --manifest-path "$MAN" --target-dir "$TARGET" --bin spg -- gate > "$OUT/spg-gate.txt" 2>&1 \
  || bad "the gate probe did not run (see evidence/gate-run/spg-gate.txt)"
"$CARGO_BIN" run --offline -q --manifest-path "$MAN" --target-dir "$TARGET" --bin spg -- types > "$OUT/spg-types.txt" 2>&1 \
  || bad "the types probe did not run (see evidence/gate-run/spg-types.txt)"

# A transcript line with its column padding collapsed.
line() { sed -E 's/^ +//; s/ +/ /g' < "$1"; }
# A whole-line, fixed-string comparison, so no regex metacharacter can loosen a row.
expect_line() { line "$1" | grep -q -x -F -- "$2" || bad "$(basename "$1") lacks the row: $2 ($3)"; }

# A. Gate detail strings and statement shapes.
while IFS= read -r row; do
  [ -n "$row" ] || continue
  expect_line "$OUT/spg-gate.txt" "$row" "gate detail string or statement shape"
done <<'ROWS'
lint_sql multi Err(expected exactly one SQL statement, found 2)
breakout-1 Err(expected exactly one SQL statement, found 2)
breakout-END Err(trailing SQL after statement 1)
breakout-paren Err(sql parser error: Expected: end of statement, found: ) at Line: 1, Column: 12)
HOSTILE_SQL_BODY Err(trailing SQL after statement 1)
dollar-no-opener Ok(Query)
trailing semicolon Ok(Query)
plain Ok(Query)
INSERT Ok(Insert)
dml-cte Err(sql parser error: Expected: SELECT, VALUES, or a subquery in the query body, found: DELETE at Line: 1, Column: 12)
dml-cte-insert Ok(Query)
dml-cte-update Ok(Query)
select-into Ok(Query)
select-func-call Ok(Query)
select-lock Ok(Query)
ROWS

# B. Type gate. The transcript has four columns (type, old scanner verdict, cast-check verdict, parsed
# type name). The first three must match. Rows: type@scanner@cast.
esc() { printf '%s' "$1" | sed -e 's/[][().;+*?^{|]/\\&/g'; }
while IFS= read -r row; do
  [ -n "$row" ] || continue
  t="${row%%@*}"; rest="${row#*@}"; sc="${rest%%@*}"; ct="${rest#*@}"
  line "$OUT/spg-types.txt" | grep -q -E "^$(esc "$t") +$sc +$ct( |$)" \
    || bad "spg-types.txt lacks the row: $t $sc $ct (type gate)"
done <<'ROWS'
text@accept@accept
uuid@accept@accept
smallint@accept@accept
tstzrange@accept@accept
bigint@accept@accept
numeric(12,2)@reject@accept
character varying (160)@accept@accept
timestamp with time zone@accept@accept
text[]@accept@accept
text default now@accept@reject
text unique@accept@reject
text not null@accept@reject
text primary key@accept@reject
text generated always as identity@accept@reject
tstzrange null@accept@reject
text[] array@reject@reject
text; drop table x@reject@reject
text[]]@reject@reject
ROWS
# Negative control: the old scanner accepts a column constraint, the cast check rejects it.
if line "$OUT/spg-types.txt" | grep -q -E '^text unique +accept +accept( |$)'; then
  bad "negative control failed: the type check accepts a column constraint"
fi

# C. E0716. The plan's inline dialect temporary must compile; the control must fail with E0716.
if "$CARGO_BIN" build --offline -q --manifest-path "$MAN" --target-dir "$TARGET" --bin v_q > "$OUT/spg-e0716-v_q-build.txt" 2>&1; then :; else
  bad "the plan's inline dialect form did not compile (see evidence/gate-run/spg-e0716-v_q-build.txt)"
fi
if "$CARGO_BIN" build --offline -q --manifest-path "$MAN" --target-dir "$TARGET" --bin v_ctl > "$OUT/spg-e0716-control-build.txt" 2>&1; then
  bad "the control compiled: the E0716 probe cannot fail"
fi
grep -q "E0716" "$OUT/spg-e0716-control-build.txt" || bad "the control failed without E0716"

if [ "$fail" -ne 0 ]; then echo "spg gate failed"; exit 1; fi
echo "spg gate passed: 15 gate rows, 18 type rows, negative control holds, inline dialect form compiles, control fails E0716 (sqlparser 0.53.0, rustc $("$RUSTC_BIN" --version | cut -d' ' -f2))"
