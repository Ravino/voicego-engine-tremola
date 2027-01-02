#!/usr/bin/env python3
"""Generate deterministic render vectors with the tremola-tts CLI.

Usage: tools/gen_vectors.py --pack DIR --out tests/vectors/synthetic.tsv [--bin BIN]

Each TSV row is:
name<TAB>voice<TAB>timbre<TAB>speed<TAB>rate<TAB>pitch<TAB>engine<TAB>volume<TAB>text<TAB>samples<TAB>fnv1a64
'-' selects the engine default for that column. The hash is FNV-1a 64 over
little-endian S16LE PCM decoded from the WAV output.
"""
import argparse
import os
import struct
import subprocess
import sys
import tempfile

FNV_OFFSET = 14695981039346656037
FNV_PRIME = 1099511628211
MASK = (1 << 64) - 1

SPECS = [
    ("default_privet", "-", -1, -1, "-", -1, "auto", -1, "Привет, мир!"),
    ("diktor_long", "diktor", -1, -1, "-", -1, "auto", -1,
     "Привет, мир! Это проверка синтеза речи на длинной фразе, и ещё одно предложение для оценки скорости."),
    ("petrovich", "petrovich", -1, -1, "-", -1, "auto", -1, "Привет, мир!"),
    ("faraon", "faraon", -1, -1, "-", -1, "auto", -1, "Привет, мир!"),
    ("gremlin", "gremlin", -1, -1, "-", -1, "auto", -1, "Привет, мир!"),
    ("kingkong", "kingkong", -1, -1, "-", -1, "auto", -1, "Привет, мир!"),
    ("mysh", "mysh", -1, -1, "-", -1, "auto", -1, "Привет, мир!"),
    ("elfy", "elfy", -1, -1, "-", -1, "auto", -1, "Привет, мир!"),
    ("titan", "titan", -1, -1, "-", -1, "auto", -1, "Привет, мир!"),
    ("pyero", "pyero", -1, -1, "-", -1, "auto", -1, "Привет, мир!"),
    ("kapitan", "kapitan", -1, -1, "-", -1, "auto", -1, "Привет, мир!"),
    ("timbre0", "-", 0, -1, "-", -1, "auto", -1, "Привет, мир!"),
    ("timbre9", "-", 9, -1, "-", -1, "auto", -1, "Привет, мир!"),
    ("speed0", "-", -1, 0, "-", -1, "auto", -1, "Привет, мир!"),
    ("speed9", "-", -1, 9, "-", -1, "auto", -1, "Привет, мир!"),
    ("pitch0", "-", -1, -1, "-", 0, "auto", -1, "Привет, мир!"),
    ("pitch100", "-", -1, -1, "-", 100, "auto", -1, "Привет, мир!"),
    ("volume05", "-", -1, -1, "-", -1, "auto", 0.5, "Привет, мир!"),
    ("command_timbre_speed", "-", -1, -1, "-", -1, "auto", -1, "{ Тембр 9 Скорость 0 } Привет, мир!"),
    ("numbers", "-", -1, -1, "-", -1, "auto", -1, "Числа 0, 1, 123, 7890 и 1000000."),
    ("date_time", "-", -1, -1, "-", -1, "auto", -1, "Дата 01.01.2026, время 9:30, 21 января 2026 года."),
    ("abbrev", "-", -1, -1, "-", -1, "auto", -1, "Т.е. это т.д., ул. Ленина, д. 5."),
    ("latin", "-", -1, -1, "-", -1, "auto", -1, "Hello world! Test speech."),
    ("english_phrase", "-", -1, -1, "-", -1, "auto", -1,
     "The quick brown fox jumps over the lazy dog."),
    ("english_unknown", "-", -1, -1, "-", -1, "auto", -1,
     "unknownword blorptastic qwerty xyzzy."),
    ("english_acronyms", "-", -1, -1, "-", -1, "auto", -1, "IBM CPU NASA MP3."),
    ("english_contraction", "-", -1, -1, "-", -1, "auto", -1,
     "Don't stop. What's up? x-ray."),
    ("english_mixed", "-", -1, -1, "-", -1, "auto", -1,
     "Привет hello мир! Linux music."),
    ("english_numeral", "-", -1, -1, "-", -1, "auto", -1, "2nd and 10th."),
    ("english_builtin", "petrovich", -1, -1, "-", -1, "auto", -1,
     "The quick brown fox jumps over the lazy dog."),
    ("questions", "-", -1, -1, "-", -1, "auto", -1, "Как дела? Кто же это? Сколько стоит этот дом?"),
    ("rate2", "diktor", -1, -1, "2.0", -1, "auto", -1, "Привет, мир!"),
    ("rate05", "diktor", -1, -1, "0.5", -1, "auto", -1, "Привет, мир!"),
    ("allophon_force", "diktor", -1, -1, "-", -1, "allophon", -1, "Привет, мир!"),
    ("front_equals", "-", -1, -1, "-", -1, "auto", -1, "2=2."),
    ("front_plus", "-", -1, -1, "-", -1, "auto", -1, "а+2."),
    ("front_bog", "-", -1, -1, "-", -1, "auto", -1, "Бог идёт."),
    ("front_upper", "-", -1, -1, "-", -1, "auto", -1, "АБВ."),
    ("front_digits", "-", -1, -1, "-", -1, "auto", -1, "1-й."),
    ("front_latin", "-", -1, -1, "-", -1, "auto", -1, "Linux music."),
    ("front_terminal", "-", -1, -1, "-", -1, "auto", -1, "Привет"),
]


def parse_wav_pcm(path):
    data = open(path, "rb").read()
    if len(data) < 44 or data[:4] != b"RIFF" or data[8:12] != b"WAVE":
        raise RuntimeError("bad WAV")
    off = 12
    while off + 8 <= len(data):
        cid = data[off:off + 4]
        n = struct.unpack_from("<I", data, off + 4)[0]
        if cid == b"data":
            return data[off + 8:off + 8 + n]
        off += 8 + n + (n & 1)
    raise RuntimeError("no data chunk")


def fnv(pcm):
    h = FNV_OFFSET
    for b in pcm:
        h ^= b
        h = (h * FNV_PRIME) & MASK
    return h


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--pack", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--bin", default="target/release/tremola-tts")
    ap.add_argument("--only", default=None, help="comma-separated vector names")
    args = ap.parse_args()
    only = set(args.only.split(",")) if args.only else None
    rows = []
    tmpd = tempfile.mkdtemp(prefix="tremola-vec-", dir=os.environ.get("TMPDIR") or os.path.dirname(os.path.abspath(args.out)))
    for spec in SPECS:
        name, voice, timbre, speed, rate, pitch, engine, volume, text = spec
        if only and name not in only:
            continue
        wav = os.path.join(tmpd, "v.wav")
        cmd = [args.bin, "render", "--pack", args.pack, "--text", text, "--out", wav]
        if voice != "-": cmd += ["--voice", voice]
        if timbre >= 0: cmd += ["--timbre", str(timbre)]
        if speed >= 0: cmd += ["--speed", str(speed)]
        if rate != "-": cmd += ["--rate", rate]
        if pitch >= 0: cmd += ["--pitch", str(pitch)]
        if volume >= 0: cmd += ["--volume", str(volume)]
        if engine != "auto": cmd += ["--engine", engine]
        subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        pcm = parse_wav_pcm(wav)
        samples = len(pcm) // 2
        rows.append("\t".join([name, voice, str(timbre), str(speed), str(rate),
                               str(pitch), engine, str(volume), text,
                               str(samples), f"{fnv(pcm):016x}"]))
    header = ("# name\tvoice\ttimbre\tspeed\trate\tpitch\tengine\tvolume\ttext\tsamples\tfnv1a64\n"
              "# Generated by tools/gen_vectors.py (deterministic; '-' = default).\n")
    with open(args.out, "w", encoding="utf-8") as f:
        f.write(header)
        f.write("\n".join(rows) + "\n")
    print(f"wrote {len(rows)} vectors to {args.out}")


if __name__ == "__main__":
    sys.exit(main())
