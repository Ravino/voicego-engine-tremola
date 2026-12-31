#!/usr/bin/env bash
# Package a deterministic release bundle for one platform.
#
# Usage: scripts/package_release.sh PLATFORM [TAG] [OUTDIR]
# or:    scripts/package_release.sh VERSION PLATFORM [TAG] [OUTDIR]
#   VERSION  numeric version without leading v (default: contents of VERSION)
#   PLATFORM linux-amd64 or linux-arm64
#   TAG      release tag (default: v$VERSION)
#   OUTDIR   output directory (default: release-assets)
#
# Expects ./scripts/build_ffi.sh to have staged dist/{lib,include,bin}.
set -Eeuo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

FILE_VERSION="$(tr -d '[:space:]' < VERSION)"
if [ "${1:-}" = "linux-amd64" ] || [ "${1:-}" = "linux-arm64" ]; then
    VERSION="$FILE_VERSION"
    PLATFORM="$1"
    TAG="${2:-v$VERSION}"
    OUTDIR="${3:-release-assets}"
else
    VERSION="${1:-$FILE_VERSION}"
    PLATFORM="${2:?platform}"
    TAG="${3:-v$VERSION}"
    OUTDIR="${4:-release-assets}"
fi
if [ "$VERSION" != "$FILE_VERSION" ]; then
    echo "package_release.sh: VERSION $VERSION != VERSION file $FILE_VERSION" >&2
    exit 1
fi
case "$PLATFORM" in
    linux-amd64|linux-arm64) ;;
    *) echo "package_release.sh: unsupported platform $PLATFORM" >&2; exit 1 ;;
esac

for f in dist/lib/libtremola_tts.a dist/lib/libtremola_tts.so \
         dist/include/tremola_tts.h dist/bin/tremola-tts; do
    if [ ! -f "$f" ]; then
        echo "package_release.sh: missing $f (run scripts/build_ffi.sh first)" >&2
        exit 1
    fi
done

STAGE="$ROOT/build/release-stage-$PLATFORM"
rm -rf "$STAGE"
mkdir -p "$STAGE/include" "$STAGE/docs" "$STAGE/tools" "$STAGE/scripts" \
         "$STAGE/tests/c" "$STAGE/tests/vectors" "$STAGE/configs"

install -m 0644 dist/lib/libtremola_tts.a "$STAGE/libtremola_tts.a"
install -m 0755 dist/lib/libtremola_tts.so "$STAGE/libtremola_tts.so"
install -m 0644 dist/include/tremola_tts.h "$STAGE/include/tremola_tts.h"
install -m 0755 dist/bin/tremola-tts "$STAGE/tremola-tts"
install -m 0644 README.md CHANGELOG.md LICENSE LICENSE-MIT LICENSE-APACHE "$STAGE/"
install -m 0644 docs/*.md "$STAGE/docs/"
install -m 0644 configs/*.json "$STAGE/configs/"
install -m 0644 tools/*.py "$STAGE/tools/"
install -m 0755 scripts/gate.sh scripts/ffi_c_test.sh scripts/package_voicepack.sh \
    scripts/make_synthetic_pack.py "$STAGE/scripts/"
install -m 0644 tests/c/abi_smoke.c "$STAGE/tests/c/abi_smoke.c"
install -m 0644 tests/vectors/*.tsv "$STAGE/tests/vectors/"
printf '%s\n' "$VERSION" > "$STAGE/VERSION"
chmod 0644 "$STAGE/VERSION"

find "$STAGE" -type d -exec chmod 0755 {} +
find "$STAGE" -type f ! -perm -u+x -exec chmod 0644 {} +
find "$STAGE" -type f -perm -u+x -exec chmod 0755 {} +
find "$STAGE" -exec touch -h -d '@0' {} +

(
    cd "$STAGE"
    find . -type f ! -name SHA256SUMS -printf '%P\n' | LC_ALL=C sort \
        | while IFS= read -r rel; do
            printf '%s  %s\n' "$(sha256sum "$rel" | cut -d' ' -f1)" "$rel"
        done > SHA256SUMS
    chmod 0644 SHA256SUMS
    touch -d '@0' SHA256SUMS
)

mkdir -p "$OUTDIR"
ARCHIVE="tremola-tts-${VERSION}-${PLATFORM}.tar.gz"
(
    cd "$STAGE"
    find . -mindepth 1 -printf '%P\n' | LC_ALL=C sort \
        | tar --format=gnu --no-recursion --mtime='UTC 1970-01-01' \
              --owner=0 --group=0 --numeric-owner -cf - -T - \
        | gzip -n -9 > "$ROOT/$OUTDIR/$ARCHIVE"
)
(
    cd "$OUTDIR"
    sha256sum "$ARCHIVE" > "${ARCHIVE}.sha256"
)

RUSTC_VERSION="$(rustc --version 2>/dev/null || echo unknown)"
python3 - "$ROOT/$OUTDIR" "$ARCHIVE" "$VERSION" "$TAG" "$PLATFORM" "$RUSTC_VERSION" "$STAGE" <<'PY'
import hashlib, json, os, sys
outdir, archive, version, tag, platform, rustc, stage = sys.argv[1:]
files = {}
for root, _dirs, names in os.walk(stage):
    for name in sorted(names):
        if name == "SHA256SUMS" and root == stage:
            continue
        path = os.path.join(root, name)
        rel = os.path.relpath(path, stage)
        h = hashlib.sha256()
        with open(path, "rb") as f:
            for chunk in iter(lambda: f.read(1 << 20), b""):
                h.update(chunk)
        files[rel] = h.hexdigest()
with open(os.path.join(outdir, archive), "rb") as f:
    archive_hash = hashlib.sha256(f.read()).hexdigest()
manifest = {
    "name": "tremola-tts",
    "version": version,
    "tag": tag,
    "platform": platform,
    "archive": archive,
    "archive_sha256": archive_hash,
    "rustc": rustc,
    "files": dict(sorted(files.items())),
}
manifest_name = archive[:-len(".tar.gz")] + ".manifest.json"
with open(os.path.join(outdir, manifest_name), "w", encoding="utf-8") as f:
    json.dump(manifest, f, indent=2, sort_keys=True)
    f.write("\n")
print(manifest_name)
PY

echo "packaged $OUTDIR/$ARCHIVE"
cat "$OUTDIR/${ARCHIVE}.sha256"
