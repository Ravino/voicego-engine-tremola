#!/usr/bin/env bash
# Build, test, format, clippy, C ABI smoke, clean scan and quality gate.
# Optional: TREMOLA_TEST_PACK=/path/to/voicepack adds real-pack tests and gate.
set -Eeuo pipefail
cd "$(dirname "$0")/.."

if ! command -v cargo >/dev/null 2>&1 && [ -n "${TREMOLA_RUST_TOOLCHAIN:-}" ] && [ -d "$TREMOLA_RUST_TOOLCHAIN" ]; then
    export CARGO_HOME="${CARGO_HOME:-$TREMOLA_RUST_TOOLCHAIN/cargo}"
    export RUSTUP_HOME="${RUSTUP_HOME:-$TREMOLA_RUST_TOOLCHAIN/rustup}"
    tc="$(find "$RUSTUP_HOME/toolchains" -mindepth 1 -maxdepth 1 -type d 2>/dev/null | sort | head -n 1)"
    [ -n "$tc" ] && export PATH="$tc/bin:$TREMOLA_RUST_TOOLCHAIN/cargo/bin:$PATH"
fi
if ! command -v cargo >/dev/null 2>&1; then
    echo "gate.sh: cargo not found on PATH (set TREMOLA_RUST_TOOLCHAIN)" >&2
    exit 1
fi

PACK="${TREMOLA_TEST_PACK:-}"
SYNTH="build/ci-pack/full"

echo "== fmt =="
cargo fmt --all -- --check

echo "== clippy =="
cargo clippy --all-targets --locked

echo "== build release =="
cargo build --release --locked --lib --bins

echo "== synthetic pack =="
python3 -I scripts/make_synthetic_pack.py "$SYNTH" full

echo "== tests =="
if [ -n "$PACK" ]; then
    TREMOLA_TEST_PACK="$PACK" TREMOLA_SYNTHETIC_TEST_PACK="$SYNTH" cargo test --release --locked
else
    TREMOLA_SYNTHETIC_TEST_PACK="$SYNTH" cargo test --release --locked
fi

echo "== clean scan =="
if [ -n "$PACK" ]; then
    python3 -I scripts/check_clean.py --pack "$SYNTH" --pack "$PACK"
else
    python3 -I scripts/check_clean.py --pack "$SYNTH"
fi

echo "== C ABI build and smoke =="
./scripts/build_ffi.sh --locked
./scripts/ffi_c_test.sh "$SYNTH"
if [ -n "$PACK" ]; then
    ./scripts/ffi_c_test.sh "$PACK"
fi

echo "== quality gate =="
python3 -I tools/gate.py --pack "$SYNTH" --bin target/release/tremola-tts
if [ -n "$PACK" ]; then
    python3 -I tools/gate.py --pack "$PACK" --bin target/release/tremola-tts
fi

echo "== shared library linkage and exported symbols =="
ldd dist/lib/libtremola_tts.so | tee build/ldd.txt
if grep -vE 'linux-vdso|libgcc_s\.so|libm\.so|libc\.so|ld-linux' build/ldd.txt | grep -q '=>'; then
    echo "unexpected runtime dependency" >&2
    exit 1
fi
if nm -D --defined-only dist/lib/libtremola_tts.so | grep -E ' T ' | grep -v ' tremola_tts_' | grep -q .; then
    echo "unexpected exported text symbol" >&2
    exit 1
fi
nm -D --defined-only dist/lib/libtremola_tts.so | grep ' tremola_tts_' | sort

echo "== deterministic engine bundle dry run =="
VERSION="$(tr -d '[:space:]' < VERSION)"
rm -rf build/dry-run-assets build/dry-run-assets-2
./scripts/package_release.sh "$VERSION" linux-amd64 "v$VERSION" build/dry-run-assets >/dev/null
./scripts/package_release.sh "$VERSION" linux-amd64 "v$VERSION" build/dry-run-assets-2 >/dev/null
cmp build/dry-run-assets/tremola-tts-${VERSION}-linux-amd64.tar.gz \
    build/dry-run-assets-2/tremola-tts-${VERSION}-linux-amd64.tar.gz
tar -tzf build/dry-run-assets/tremola-tts-${VERSION}-linux-amd64.tar.gz > build/release-members.txt
sed -n '1,20p' build/release-members.txt

echo "== deterministic voice pack dry run =="
rm -rf build/vp-dry-1 build/vp-dry-2
./scripts/package_voicepack.sh "$SYNTH" build/vp-dry-1 >/dev/null
./scripts/package_voicepack.sh "$SYNTH" build/vp-dry-2 >/dev/null
cmp build/vp-dry-1/tremola-voice-full-1.0.0.tar.gz build/vp-dry-2/tremola-voice-full-1.0.0.tar.gz
tar -tzf build/vp-dry-1/tremola-voice-full-1.0.0.tar.gz

echo "gate OK"
