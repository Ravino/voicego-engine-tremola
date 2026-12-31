#!/usr/bin/env python3
"""Quality gate for a Tremola voice pack: voices, streaming, latency, cancel,
controls, commands, dictionaries and determinism. Uses only the standard
library and the built tremola-tts CLI.

Usage: tools/gate.py --pack DIR [--bin target/release/tremola-tts]
"""
import argparse
import hashlib
import json
import os
import re
import struct
import subprocess
import sys
import tempfile

VOICE_IDS = ["diktor", "petrovich", "faraon", "gremlin", "kingkong",
             "mysh", "elfy", "titan", "pyero", "kapitan"]
LONG_TEXT = (
    "Привет, мир! Это проверка потокового синтеза речи на длинной фразе, "
    "и ещё одно предложение для оценки скорости и отмены. "
    "Числа 123 и 7890, дата 01.01.2026, т.е. hello world."
)


def run(bin_path, args, cwd=None, check=True):
    r = subprocess.run([bin_path] + args, cwd=cwd, capture_output=True, text=True)
    if check and r.returncode != 0:
        raise RuntimeError(f"command failed ({r.returncode}): {' '.join(args)}\n{r.stderr}")
    return r


def wav_data(path):
    data = open(path, "rb").read()
    if len(data) < 44 or data[:4] != b"RIFF" or data[8:12] != b"WAVE":
        raise RuntimeError("bad wav")
    off = 12
    while off + 8 <= len(data):
        cid = data[off:off + 4]
        n = struct.unpack_from("<I", data, off + 4)[0]
        if cid == b"data":
            return data[off + 8:off + 8 + n]
        off += 8 + n + (n & 1)
    raise RuntimeError("no data chunk")


def parse_kv(text):
    out = {}
    for tok in text.strip().split():
        if "=" in tok:
            k, v = tok.split("=", 1)
            out[k] = v
    return out


def render(bin_path, pack, tmp, text, extra=None, name="r.wav"):
    wav = os.path.join(tmp, name)
    args = ["render", "--pack", pack, "--text", text, "--out", wav]
    if extra:
        args += extra
    r = run(bin_path, args)
    return wav, r


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--pack", required=True)
    ap.add_argument("--bin", default="target/release/tremola-tts")
    args = ap.parse_args()
    pack = os.path.abspath(args.pack)
    bin_path = os.path.abspath(args.bin) if os.path.sep in args.bin else args.bin
    if not os.path.isfile(bin_path) and os.path.isfile(os.path.join(os.getcwd(), args.bin)):
        bin_path = os.path.abspath(args.bin)
    checks = []
    metrics = {}

    def ok(cond, name, detail=""):
        checks.append((name, bool(cond), detail))
        if not cond:
            raise RuntimeError(f"gate check failed: {name} {detail}")

    tmp = tempfile.mkdtemp(prefix="tremola-gate-", dir=os.environ.get("TMPDIR") or None)
    # voices
    r = run(bin_path, ["list", "voices", "--pack", pack, "--json"])
    voices = json.loads(r.stdout)
    ids = [v["id"] for v in voices]
    ok(sorted(ids) == sorted(VOICE_IDS) and len(ids) == 10, "voices_exact_10", str(ids))
    for v in voices:
        w, _ = render(bin_path, pack, tmp, "Привет, мир!", ["--voice", v["id"]], f"v_{v['id']}.wav")
        ok(os.path.getsize(w) > 1000, f"voice_{v['id']}_audio")
        metrics[f"voice_{v['id']}_samples"] = len(wav_data(w)) // 2

    # streaming equivalence across chunk sizes + latency
    first_short = first_long = None
    for label, text in [("short", "Привет, мир!"), ("long", LONG_TEXT)]:
        full_wav, _ = render(bin_path, pack, tmp, text, None, f"full_{label}.wav")
        full_pcm = wav_data(full_wav)
        for chunk in (256, 1024, 4096):
            out_wav = os.path.join(tmp, f"stream_{label}_{chunk}.wav")
            r = run(bin_path, ["stream", "--pack", pack, "--text", text,
                               "--chunk", str(chunk), "--out", out_wav])
            st = parse_kv(r.stdout)
            ok(wav_data(out_wav) == full_pcm, f"stream_{label}_chunk{chunk}_equals_render")
            ok(int(st["chunks"]) == (len(full_pcm) // 2 + chunk - 1) // chunk,
               f"stream_{label}_chunk{chunk}_chunk_count")
            lat = float(st["first_chunk_ms"].rstrip("ms"))
            ok(lat <= 50.0, f"stream_{label}_chunk{chunk}_first_chunk_latency", f"{lat:.3f} ms")
            if label == "short" and first_short is None:
                first_short = lat
            if label == "long" and first_long is None:
                first_long = lat
            metrics[f"first_chunk_ms_{label}_chunk{chunk}"] = round(lat, 3)
            metrics[f"rtf_{label}_chunk{chunk}"] = round(float(st["rtf"]), 1)
        # pre-cancel after 1 chunk equals first chunk prefix
        part_wav = os.path.join(tmp, f"cancel0_{label}.wav")
        r = run(bin_path, ["cancel", "--pack", pack, "--text", text, "--chunk", "1024",
                           "--out", part_wav])
        st = parse_kv(r.stdout)
        ok(st.get("cancelled") == "true", f"cancel_{label}_flag")
        ok(wav_data(part_wav) == full_pcm[:1024 * 2], f"cancel_{label}_prefix")

    # cancel prefixes 1/2/3/5 chunks
    full_wav, _ = render(bin_path, pack, tmp, LONG_TEXT, None, "full_cancel.wav")
    full_pcm = wav_data(full_wav)
    for k in (1, 2, 3, 5):
        part = os.path.join(tmp, f"cancel_{k}.wav")
        r = run(bin_path, ["stream", "--pack", pack, "--text", LONG_TEXT, "--chunk", "1024",
                           "--cancel-after-chunks", str(k), "--out", part])
        st = parse_kv(r.stdout)
        got = wav_data(part)
        ok(st.get("cancelled") == "true", f"cancel_{k}_cancelled")
        ok(int(st["chunks"]) == k, f"cancel_{k}_chunks", st.get("chunks", ""))
        ok(got == full_pcm[:k * 1024 * 2], f"cancel_{k}_prefix")

    # render deterministic, raw/internal deterministic
    w1, _ = render(bin_path, pack, tmp, "Привет, мир!", None, "det1.wav")
    w2, _ = render(bin_path, pack, tmp, "Привет, мир!", None, "det2.wav")
    ok(open(w1, "rb").read() == open(w2, "rb").read(), "deterministic_render")

    # controls change output
    base = hashlib.sha256(open(w1, "rb").read()).hexdigest()
    for opt in (["--timbre", "0"], ["--timbre", "9"], ["--speed", "0"], ["--speed", "9"],
                ["--pitch", "0"], ["--pitch", "100"], ["--volume", "0.4"],
                ["--rate", "2.0"], ["--rate", "0.5"], ["--engine", "allophon"]):
        w, _ = render(bin_path, pack, tmp, "Привет, мир!", opt, "ctl.wav")
        h = hashlib.sha256(open(w, "rb").read()).hexdigest()
        if opt == ["--engine", "allophon"]:
            # default diktor is already ALLOPHON, so the output is unchanged
            ok(h == base, "engine_allophon_diktor_same")
        else:
            ok(h != base, f"control_{'_'.join(opt).replace('-', '')}_changes_output")
    w, _ = render(bin_path, pack, tmp, LONG_TEXT, ["--rate", "2.0"], "fast.wav")
    w2, _ = render(bin_path, pack, tmp, LONG_TEXT, ["--rate", "0.5"], "slow.wav")
    ok(len(wav_data(w)) < len(wav_data(w2)), "rate_scales_duration")

    # text commands
    wcmd, _ = render(bin_path, pack, tmp, "{ Тембр 0 Скорость 9 } Привет, мир!", None, "cmd.wav")
    ok(wav_data(wcmd) != open(w1, "rb").read()[44:], "text_commands_change_output")
    wv, _ = render(bin_path, pack, tmp, "{ Петрович } Привет, мир!", None, "cmdv.wav")
    wvo, _ = render(bin_path, pack, tmp, "Привет, мир!", ["--voice", "petrovich"], "optv.wav")
    ok(open(wv, "rb").read() == open(wvo, "rb").read(), "command_voice_equals_option")

    # dictionary override
    base_d, _ = render(bin_path, pack, tmp, "привет", None, "dict0.wav")
    dict_path = os.path.join(tmp, "user_dict.tsv")
    with open(dict_path, "w", encoding="utf-8") as f:
        f.write("при+вет\n")
    wd, _ = render(bin_path, pack, tmp, "привет", ["--dict", dict_path], "dict1.wav")
    ok(open(base_d, "rb").read() != open(wd, "rb").read(), "dictionary_changes_output")

    # info / bench smoke
    run(bin_path, ["info", "--pack", pack, "--presets"])
    rb = run(bin_path, ["bench", "--pack", pack, "--iterations", "5", "--json"])
    bench = json.loads(rb.stdout)
    metrics["bench_pack_load_ms"] = round(float(bench["pack_load_ms"]), 2)
    metrics["bench_rtf"] = round(float(bench["rtf"]), 1)
    metrics["bench_first_chunk_ms"] = round(float(bench["first_chunk_ms"]), 3)
    print(f"gate stats: {json.dumps(metrics, ensure_ascii=False)}")
    print(f"gate PASS: {len(checks)} checks on {pack}")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        print(f"gate FAILED: {exc}", file=sys.stderr)
        sys.exit(1)
