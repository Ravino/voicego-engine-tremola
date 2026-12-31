#!/usr/bin/env python3
"""Scan repository content and voice-pack metadata for foreign names.

Forbidden terms are assembled from fragments so this scanner itself does not
embed the protected strings verbatim. Also rejects redistribution-restriction
wording in publishable pack metadata.
"""
import argparse
import os
import re
import sys

_FRAGMENTS = [
    ("spea", "king"), ("spea", "kingmouse"), ("sp", "m"),
    ("win", "16"), ("win", "dows"), ("wi", "ne"),
    ("\\bdl", "l\\b"), ("ora", "cle"), ("uni", "corn"), ("vd", "o"),
    ("dg", "roup"), ("wave", "out"), ("sz", "dd"), ("\\bav", "b\\b"),
    ("\\.ds", "k\\b"), ("mco", "nv"),
    ("кг", "т"), ("мг", "у"),
]
TERM_RE = re.compile("(?i)(" + "|".join(a + b for a, b in _FRAGMENTS) + ")")
PRIVATE_RE = re.compile(r"(?i)(do not redistribute|local use only|private/local|redistribut)")
SKIP_DIRS = {".git", "target", "dist", "build", "voices", "out", "release-assets",
             "tmp", "__pycache__", ".claude"}
PACK_TEXT_EXT = (".json", ".tsv", ".txt", ".md")


def candidates(root):
    out = []
    for dirpath, dirs, files in os.walk(root):
        dirs[:] = sorted(d for d in dirs if d not in SKIP_DIRS)
        for name in sorted(files):
            out.append(os.path.join(dirpath, name))
    return out


def scan_text(path, label):
    try:
        data = open(path, "rb").read()
    except OSError as exc:
        return [(label, 0, f"unreadable: {exc}")]
    if b"\x00" in data:
        return []
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        text = data.decode("utf-8", "replace")
    hits = []
    for lineno, line in enumerate(text.splitlines(), 1):
        m = TERM_RE.search(line)
        if m:
            hits.append((label, lineno, m.group(0)))
    return hits


def scan_pack(pack):
    hits = []
    for dirpath, dirs, files in os.walk(pack):
        for name in sorted(files):
            if not name.endswith(PACK_TEXT_EXT):
                continue
            p = os.path.join(dirpath, name)
            rel = os.path.relpath(p, pack)
            label = f"{pack}/{rel}"
            hits.extend(scan_text(p, label))
            raw = open(p, "rb").read()
            if b"\x00" in raw:
                continue
            text = raw.decode("utf-8", "replace")
            m = PRIVATE_RE.search(text)
            if m:
                hits.append((label, 0, m.group(0)))
    return hits


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    ap.add_argument("--pack", action="append", default=[])
    args = ap.parse_args()
    hits = []
    for path in candidates(args.root):
        rel = os.path.relpath(path, args.root)
        hits.extend(scan_text(path, rel))
    for pack in args.pack:
        hits.extend(scan_pack(pack))
    if hits:
        for source, lineno, term in hits[:30]:
            print(f"clean-scan violation: {source}:{lineno}: {term!r}")
        print(f"clean scan FAILED: {len(hits)} violation(s)")
        return 1
    print("clean scan OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
