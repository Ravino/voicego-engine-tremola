#!/usr/bin/env python3
"""Package a Tremola voice pack as a deterministic voicepacks-v1 release asset.

Usage:
  tools/package_voice_pack.py --pack DIR [--outdir DIR] [--id full]
                              [--version 1.0.2] [--tag voicepacks-v1]
                              [--repo Ravino/voicego-engine-tremola]

Produces, in OUTDIR:
  tremola-voice-<id>-<version>.tar.gz          (voice pack files at archive root)
  tremola-voice-<id>-<version>.tar.gz.sha256   (sha256sum sidecar)
  tremola-voice-<id>-<version>.manifest.json   (per-pack manifest, schema 1)
  voicepacks-manifest.json                     (combined release manifest)
  SHA256SUMS                                   (checksums of all release files)

The pack directory must follow docs/VOICE_PACKS.md. Only Python's standard
library is used. Output archives are deterministic: sorted members, mtime/uid/
gid 0, 0644, gzip mtime 0 without file name.
"""
from __future__ import annotations

import argparse
import gzip
import hashlib
import io
import json
import os
import re
import stat
import sys
import tarfile
import tempfile
from pathlib import Path

FILE_MODE = 0o644
FIXED_MTIME = 0
MAX_FILE = 2 << 30
MAX_TOTAL = 2 << 30
VOICE_IDS = ["diktor", "petrovich", "faraon", "gremlin", "kingkong",
             "mysh", "elfy", "titan", "pyero", "kapitan"]
ROOT_REQUIRED = ("meta.tsv", "pack.json", "manifest.json", "engine.json", "voice.pcm")
ROOT_OPTIONAL = ("frontend_tables.json", "builtin_banks.bin")
DEFAULT_REPO = "Ravino/voicego-engine-tremola"

# Clean-room guard assembled from fragments so this public script stays free
# of protected names and redistribution-restriction wording.
_FORBIDDEN = (
    "spea" + "king",
    "sp" + "m",
    "win" + "16",
    "win" + "dows",
    "wi" + "ne",
    r"\bdl" + r"l\b",
    "ora" + "cle",
    "uni" + "corn",
    "vd" + "o",
    "dg" + "roup",
    "wave" + "out",
    "sz" + "dd",
    r"\bav" + r"b\b",
    r"\.ds" + r"k\b",
    "mco" + "nv",
    "spea" + "kingmouse",
    "".join(map(chr, (0x43a, 0x433, 0x442))),
    "".join(map(chr, (0x43c, 0x433, 0x443))),
)
FORBIDDEN_RE = re.compile("(?i)(" + "|".join(_FORBIDDEN) + ")")
PRIVATE_RE = re.compile(r"(?i)(do not redistribute|local use only|private/local|redistribut)")
SEMVER_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+(?:[-+][0-9A-Za-z.-]+)?$")


class PackError(RuntimeError):
    pass


def fail(msg: str) -> None:
    raise PackError(msg)


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def scan_text(text: str, label: str) -> None:
    m = FORBIDDEN_RE.search(text)
    if m:
        fail(f"{label}: forbidden product/engine reference {m.group(0)!r}")
    m = PRIVATE_RE.search(text)
    if m:
        fail(f"{label}: redistribution/private wording {m.group(0)!r} is not publishable")


def parse_meta(raw: bytes, label: str) -> dict[str, str]:
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError as exc:
        fail(f"{label}: not valid UTF-8: {exc}")
    scan_text(text, label)
    fields: dict[str, str] = {}
    for lineno, line in enumerate(text.splitlines(), 1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        if "\t" not in line:
            fail(f"{label}:{lineno}: expected key<TAB>value")
        key, value = line.split("\t", 1)
        key = key.strip()
        value = value.strip()
        if not key or key in fields:
            fail(f"{label}:{lineno}: duplicate or empty key")
        fields[key] = value
    for req in ("name", "engine", "language", "sample_rate", "version"):
        if not fields.get(req):
            fail(f"{label}: missing required key {req!r}")
    return fields


def collect_pack(pack_dir: Path, allowed_dict: set[str]) -> dict[str, bytes]:
    if pack_dir.is_symlink() or not pack_dir.is_dir():
        fail(f"pack directory is not a real directory: {pack_dir}")
    entries: dict[str, bytes] = {}
    total = 0
    for root, dirs, files in os.walk(pack_dir, followlinks=False):
        dirs.sort()
        for d in dirs:
            p = Path(root) / d
            if p.is_symlink():
                fail(f"symlink directory not allowed: {p}")
            if Path(root) == pack_dir and d != "dicts":
                fail(f"unexpected directory in pack root: {d!r}")
            if Path(root) != pack_dir:
                fail(f"unexpected nested directory: {p}")
        for name in sorted(files):
            p = Path(root) / name
            rel = p.relative_to(pack_dir).as_posix()
            if name.startswith("."):
                fail(f"hidden file not allowed: {rel}")
            st = p.lstat()
            if stat.S_ISLNK(st.st_mode) or not stat.S_ISREG(st.st_mode):
                fail(f"{rel}: must be a regular file")
            if st.st_size <= 0 or st.st_size > MAX_FILE:
                fail(f"{rel}: invalid size {st.st_size}")
            if rel in ROOT_REQUIRED or rel in ROOT_OPTIONAL:
                pass
            elif rel.startswith("dicts/") and rel in allowed_dict:
                pass
            else:
                fail(f"unexpected file in pack directory: {rel!r}")
            total += st.st_size
            if total > MAX_TOTAL:
                fail("pack payload too large")
            entries[rel] = p.read_bytes()
    missing = [r for r in ROOT_REQUIRED if r not in entries]
    if missing:
        fail(f"pack directory missing: {', '.join(missing)}")
    return entries


def validate_pack(pack_id: str, entries: dict[str, bytes], label: str) -> dict:
    for name, data in entries.items():
        if name.endswith((".json", ".tsv")):
            try:
                text = data.decode("utf-8")
            except UnicodeDecodeError as exc:
                fail(f"{label}/{name}: not valid UTF-8: {exc}")
            scan_text(text, f"{label}/{name}")
    meta = parse_meta(entries["meta.tsv"], f"{label}/meta.tsv")
    if meta["name"] != pack_id:
        fail(f"{label}: meta name {meta['name']!r} != {pack_id!r}")
    if meta["engine"] != "tremola":
        fail(f"{label}: meta engine {meta['engine']!r} != 'tremola'")
    if meta["language"] != "ru":
        fail(f"{label}: meta language {meta['language']!r} != 'ru'")
    if meta["sample_rate"] != "22050":
        fail(f"{label}: meta sample_rate {meta['sample_rate']!r} != '22050'")
    try:
        pack = json.loads(entries["pack.json"].decode("utf-8"))
        manifest = json.loads(entries["manifest.json"].decode("utf-8"))
        engine = json.loads(entries["engine.json"].decode("utf-8"))
        front = json.loads(entries["frontend_tables.json"].decode("utf-8")) if "frontend_tables.json" in entries else None
    except json.JSONDecodeError as exc:
        fail(f"{label}: invalid JSON: {exc}")
    if pack.get("format") != "voicego.tremola.voicepack" or pack.get("version") != 1:
        fail(f"{label}: pack.json format/version mismatch")
    if pack.get("engine") != "tremola" or pack.get("id") != pack_id:
        fail(f"{label}: pack.json engine/id mismatch")
    if pack.get("sample_rate") != 22050 or pack.get("channels") != 1:
        fail(f"{label}: pack.json audio format mismatch")
    voices = pack.get("voices", [])
    ids = [v.get("id") for v in voices]
    if isinstance(ids, list) and sorted(ids) == sorted(VOICE_IDS) and len(ids) == 10:
        pass
    else:
        fail(f"{label}: pack.json voices must be exactly the 10 character voice ids")
    for v in voices:
        if not isinstance(v.get("name"), str) or not v["name"].strip():
            fail(f"{label}: voice {v.get('id')!r} has empty display name")
    if pack.get("default_voice") not in VOICE_IDS:
        fail(f"{label}: pack.json default_voice invalid")
    table = pack.get("preset_table")
    if not isinstance(table, list) or len(table) != 10 or any(not isinstance(r, list) or len(r) != 6 for r in table):
        fail(f"{label}: pack.json preset_table must be 10 rows x 6 integers")
    meta_voices = set(meta.get("voices", "").split(","))
    if meta_voices != set(VOICE_IDS):
        fail(f"{label}: meta.tsv voices list mismatch")
    if manifest.get("format") != "tremola-pack/1":
        fail(f"{label}: manifest.json format mismatch")
    if manifest.get("sample_rate") != 22050 or manifest.get("channels") != 1:
        fail(f"{label}: manifest.json audio format mismatch")
    if manifest.get("pcm_file") != "voice.pcm":
        fail(f"{label}: manifest.json pcm_file must be voice.pcm")
    pcm = entries["voice.pcm"]
    units = manifest.get("units", [])
    if not isinstance(units, list) or len(units) < 1:
        fail(f"{label}: manifest.json has no units")
    seen_ids = set()
    marks_total = 0
    for u in units:
        uid = u.get("id")
        if not isinstance(uid, str) or not re.fullmatch(r"[0-9]{6}", uid) or uid in seen_ids:
            fail(f"{label}: invalid or duplicate unit id {uid!r}")
        seen_ids.add(uid)
        off = u.get("pcm_offset")
        n = u.get("pcm_samples")
        if not isinstance(off, int) or not isinstance(n, int) or off < 0 or n <= 0:
            fail(f"{label}: unit {uid} invalid offset/samples")
        if off + 4 + n * 2 > len(pcm):
            fail(f"{label}: unit {uid} exceeds voice.pcm")
        stored = int.from_bytes(pcm[off:off + 4], "little")
        if stored != n:
            fail(f"{label}: unit {uid} length header {stored} != {n}")
        marks = u.get("pitch_marks", [])
        if marks:
            marks_total += 1
            if any(not isinstance(m, int) or m < 0 or m > n + 16 for m in marks):
                fail(f"{label}: unit {uid} pitch_marks out of range")
    if manifest.get("dictionaries") != pack.get("dictionaries"):
        fail(f"{label}: dictionary tables differ between manifest.json and pack.json")
    for rel in manifest.get("dictionaries", {}).values():
        if rel not in entries:
            fail(f"{label}: missing dictionary file {rel!r}")
    if engine.get("format") != "tremola-engine/1":
        fail(f"{label}: engine.json format mismatch")
    if not isinstance(engine.get("presets"), list) or len(engine["presets"]) != 10:
        fail(f"{label}: engine.json must have 10 presets")
    if not isinstance(engine.get("allophon"), dict) or not isinstance(engine.get("phone_groups"), dict):
        fail(f"{label}: engine.json missing allophon/phone_groups")
    if front is not None and not isinstance(front, dict):
        fail(f"{label}: frontend_tables.json must be an object")
    if "builtin_banks.bin" in entries and engine.get("builtin"):
        bt = engine["builtin"]
        need = max(bt["male"]["bank_offset"] + bt["male"]["bank_len"],
                   bt["female"]["bank_offset"] + bt["female"]["bank_len"])
        if len(entries["builtin_banks.bin"]) < need:
            fail(f"{label}: builtin_banks.bin too short")
    return {
        "name": pack_id,
        "display_name": pack.get("name", pack_id),
        "engine": "tremola",
        "language": pack.get("language", "ru"),
        "sample_rate": 22050,
        "channels": 1,
        "voice_ids": VOICE_IDS,
        "voices": [{"id": v["id"], "name": v["name"]} for v in voices],
        "preset_table": table,
        "units": len(units),
        "units_with_pitch_marks": marks_total,
        "pcm_bytes": len(pcm),
        "pcm_sha256": sha256_bytes(pcm),
        "has_frontend_tables": front is not None,
        "has_en_front": "en_front" in manifest.get("dictionaries", {}),
        "has_builtin_banks": "builtin_banks.bin" in entries,
    }


def write_deterministic_tar_gz(archive_path: Path, entries: dict[str, bytes]) -> tuple[str, int]:
    archive_path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(prefix=f".{archive_path.name}.", suffix=".tmp", dir=str(archive_path.parent))
    tmp_path = Path(tmp_name)
    try:
        with os.fdopen(fd, "wb") as raw:
            with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=FIXED_MTIME, compresslevel=9) as gz:
                with tarfile.open(fileobj=gz, mode="w|", format=tarfile.USTAR_FORMAT) as tar:
                    for name in sorted(entries):
                        data = entries[name]
                        ti = tarfile.TarInfo(name)
                        ti.type = tarfile.REGTYPE
                        ti.mode = FILE_MODE
                        ti.size = len(data)
                        ti.mtime = FIXED_MTIME
                        ti.uid = ti.gid = 0
                        ti.uname = ti.gname = ""
                        tar.addfile(ti, fileobj=io.BytesIO(data))
        os.chmod(tmp_path, FILE_MODE)
        os.replace(tmp_path, archive_path)
    except Exception:
        try:
            tmp_path.unlink()
        except OSError:
            pass
        raise
    return sha256_file(archive_path), archive_path.stat().st_size


def write_json(path: Path, doc: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    payload = (json.dumps(doc, indent=2, sort_keys=True, ensure_ascii=False) + "\n").encode("utf-8")
    path.write_bytes(payload)
    os.chmod(path, FILE_MODE)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--pack", required=True, help="voice pack directory")
    ap.add_argument("--outdir", default="release-assets", help="output directory (default: release-assets)")
    ap.add_argument("--id", default="full", help="pack id (default: full)")
    ap.add_argument("--version", default="1.0.2", help="asset version (default: 1.0.2)")
    ap.add_argument("--tag", default="voicepacks-v1", help="release tag (default: voicepacks-v1)")
    ap.add_argument("--repo", default=DEFAULT_REPO, help=f"GitHub repo (default: {DEFAULT_REPO})")
    ap.add_argument("--source-url", default=None, help="override release tag URL")
    args = ap.parse_args()

    if not SEMVER_RE.match(args.version):
        fail(f"invalid asset version {args.version!r}")
    if not re.fullmatch(r"[a-z0-9_]+", args.id):
        fail(f"invalid pack id {args.id!r}")
    source_url = args.source_url or f"https://github.com/{args.repo}/releases/tag/{args.tag}"

    pack_dir = Path(args.pack)
    # First read pack.json to discover dictionary paths.
    try:
        doc = json.loads((pack_dir / "pack.json").read_text(encoding="utf-8"))
    except Exception as exc:
        fail(f"cannot read pack.json: {exc}")
    allowed_dict = set(doc.get("dictionaries", {}).values())
    entries = collect_pack(pack_dir, allowed_dict)
    info = validate_pack(args.id, entries, f"release {args.id}")

    outdir = Path(args.outdir)
    outdir.mkdir(parents=True, exist_ok=True)

    asset_id = f"tremola-voice-{args.id}"
    archive_name = f"{asset_id}-{args.version}.tar.gz"
    archive_path = outdir / archive_name
    sha, size = write_deterministic_tar_gz(archive_path, entries)
    sidecar_name = archive_name + ".sha256"
    sidecar_path = outdir / sidecar_name
    sidecar_path.write_text(f"{sha}  {archive_name}\n", encoding="ascii")
    os.chmod(sidecar_path, FILE_MODE)

    files = []
    for name in sorted(entries):
        data = entries[name]
        files.append({"path": name, "size": len(data), "sha256": sha256_bytes(data)})
    manifest_name = f"{asset_id}-{args.version}.manifest.json"
    manifest_doc = {
        "schema_version": 1,
        "name": asset_id,
        "engine": "tremola",
        "id": args.id,
        "asset_id": asset_id,
        "asset_version": args.version,
        "archive": archive_name,
        "sha256": sha,
        "size": size,
        "format": "tar.gz",
        "install_path": args.id,
        "files": files,
        "bytes": sum(item["size"] for item in files),
        "pack": info,
        "license": "Unknown (Tremola voice pack data; see release notes)",
        "license_class": "unknown",
        "license_url": source_url,
        "source_url": source_url,
        "source_revision": args.tag,
        "build_recipe": "tremola-voice-pack-release-v1",
    }
    manifest_path = outdir / manifest_name
    write_json(manifest_path, manifest_doc)

    combined = {
        "schema_version": 1,
        "name": "tremola-voicepacks",
        "engine": "tremola",
        "tag": args.tag,
        "asset_version": args.version,
        "source_url": source_url,
        "source_revision": args.tag,
        "build_recipe": "tremola-voice-pack-release-v1",
        "license": manifest_doc["license"],
        "license_class": manifest_doc["license_class"],
        "license_url": manifest_doc["license_url"],
        "assets": [
            {
                "id": args.id,
                "asset_id": asset_id,
                "asset_version": args.version,
                "archive": archive_name,
                "sha256": sha,
                "size": size,
                "manifest": manifest_name,
                "sidecar": sidecar_name,
                "install_path": args.id,
                "sample_rate": info["sample_rate"],
                "voices": info["voice_ids"],
            }
        ],
    }
    combined_name = "voicepacks-manifest.json"
    combined_path = outdir / combined_name
    write_json(combined_path, combined)

    unique_files = {
        archive_name: archive_path,
        sidecar_name: sidecar_path,
        manifest_name: manifest_path,
        combined_name: combined_path,
    }
    sums = "".join(
        f"{sha256_file(unique_files[name])}  {name}\n" for name in sorted(unique_files)
    )
    sums_path = outdir / "SHA256SUMS"
    sums_path.write_text(sums, encoding="ascii")
    os.chmod(sums_path, FILE_MODE)

    print(f"packaged voice pack {args.id} {args.version}:")
    for name in sorted(unique_files):
        print(f"  {name} ({unique_files[name].stat().st_size} bytes)")
    print("  SHA256SUMS")
    print(f"archive sha256: {sha}")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except PackError as exc:
        print(f"package_voice_pack.py: {exc}", file=sys.stderr)
        sys.exit(1)
