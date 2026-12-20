#!/usr/bin/env bash
# M5 — native self-hosted semantic analyzer vs `kolom sema --stable`.
#
# P0.4 policy: interpreted mode is explicitly excluded from semantic parity.
# The Rust implementation remains the oracle, and only a native build of the
# self-hosted `main_সিমা.ক` driver is compared against it.
#
# Output contract (docs/m5-sema-dump.md): `ERR<TAB>sema<TAB>line<TAB>col<TAB>message`,
# preceded by `ERR<TAB>lex|parse|...` records when an earlier phase fails.
# A clean fixture produces no output at all.
#
# Usage: scripts/diff-sema-selfhost.sh <kolom-exe> [golden-dir]

set -u

KOLOM="${1:?usage: diff-sema-selfhost.sh <kolom-exe> [golden-dir]}"
GOLDEN="${2:-crates/kolom-cli/tests/golden}"
SELFHOST_MAIN="selfhost/compiler/main_সিমা.ক"

if [ ! -x "$KOLOM" ]; then
    echo "kolom executable not found: $KOLOM" >&2
    exit 2
fi
if [ ! -f "$SELFHOST_MAIN" ]; then
    echo "self-hosted sema driver not found: $SELFHOST_MAIN" >&2
    exit 2
fi

run_limited() {
    if command -v timeout >/dev/null 2>&1; then
        timeout 120 "$@"
    else
        "$@"
    fi
}

build_output="$(run_limited "$KOLOM" build "$SELFHOST_MAIN" 2>&1)"
build_status=$?
NATIVE_DRIVER="$(printf '%s\n' "$build_output" | tail -n 1)"
if [ "$build_status" -ne 0 ] || [ ! -x "$NATIVE_DRIVER" ]; then
    echo "native sema driver build failed:" >&2
    printf '%s\n' "$build_output" >&2
    exit 2
fi

checked=0
mismatches=0

for dir in "$GOLDEN"/*/; do
    name=$(basename "$dir")
    src="${dir}main.ক"
    [ -f "$src" ] || continue
    checked=$((checked + 1))

    out_ref="$(run_limited "$KOLOM" sema --stable "$src" 2>&1)"
    out_native="$(run_limited "$NATIVE_DRIVER" "$src" 2>&1)"
    out_self="$(printf '%s\n' "$out_native" | sed '/^OK[[:space:]]/d')"
    if [ "$out_ref" != "$out_self" ]; then
        mismatches=$((mismatches + 1))
        echo "=== $name — differs ==="
        diff <(printf '%s\n' "$out_ref") <(printf '%s\n' "$out_self") | head -30
    fi
done

echo "$checked ফিক্সচার চেক করা হয়েছে, $mismatches-টা sema ডাম্প মিলেনি"
[ "$mismatches" -eq 0 ]
