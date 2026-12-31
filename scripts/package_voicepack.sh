#!/usr/bin/env bash
# Package a clean Tremola voice pack for the voicepacks-v1 release.
# Usage: scripts/package_voicepack.sh PACK_DIR [OUTDIR]
set -Eeuo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
PACK_DIR="${1:?usage: scripts/package_voicepack.sh PACK_DIR [OUTDIR]}"
OUTDIR="${2:-release-assets}"
exec python3 -I tools/package_voice_pack.py --pack "$PACK_DIR" --outdir "$OUTDIR" \
    --id full --version 1.0.0 --tag voicepacks-v1
