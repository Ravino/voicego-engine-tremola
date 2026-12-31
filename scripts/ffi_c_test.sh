#!/usr/bin/env bash
# Compile and run the C ABI smoke test against dist/lib/libtremola_tts.so.
# Usage: scripts/ffi_c_test.sh PACK_DIR [DICT_FILE]
set -Eeuo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
PACK="${1:-${TREMOLA_TEST_PACK:-build/ci-pack/full}}"
if [ ! -f "$PACK/pack.json" ]; then
    echo "ffi_c_test.sh: pack not found at $PACK (build synthetic or pass a pack)" >&2
    exit 1
fi
if [ ! -f dist/lib/libtremola_tts.so ]; then
    ./scripts/build_ffi.sh --locked
fi
DICT="${2:-}"
TMP_BUILD="$ROOT/build/ffi-test"
mkdir -p "$TMP_BUILD"
if [ -z "$DICT" ]; then
    DICT="$TMP_BUILD/user_dict.tsv"
    printf 'при+вет\n' > "$DICT"
fi
cc -O2 -Wall -Wextra -Iinclude tests/c/abi_smoke.c \
    -Ldist/lib -ltremola_tts -Wl,-rpath,"$ROOT/dist/lib" -lpthread \
    -o "$TMP_BUILD/abi_smoke"
"$TMP_BUILD/abi_smoke" "$PACK" "$DICT"
