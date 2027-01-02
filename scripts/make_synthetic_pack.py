#!/usr/bin/env python3
"""Write a minimal deterministic synthetic Tremola voice pack for CI tests.

Usage: scripts/make_synthetic_pack.py <pack_dir> [pack_id]

The pack follows docs/VOICE_PACKS.md, contains generated non-speech waveform
units for the fallback ALLOPHON phone groups and no proprietary data. It
exercises pack loading, rendering, streaming, cancellation, commands, C ABI
and the CLI without any private voice bank or frontend tables.
"""
import json
import os
import struct
import sys

SR = 22050
UNIT_SAMPLES = 320
GROUPS = {
    "00": (90, False), "01": (90, False), "02": (90, False), "03": (90, False),
    "04": (90, False), "05": (90, False), "06": (90, False),
    "11": (90, False), "12": (90, False), "13": (90, False), "14": (90, False),
    "15": (90, False), "16": (90, False), "21": (90, False), "22": (90, False),
    "23": (90, False), "24": (90, False), "25": (90, False), "26": (90, False),
    "31": (90, False), "32": (90, False), "33": (90, False), "34": (90, False),
    "35": (90, False), "36": (90, False), "41": (90, False), "42": (90, False),
    "43": (90, False), "44": (90, False), "51": (90, False), "52": (90, False),
    "54": (90, False), "55": (90, False), "56": (90, False), "57": (90, False),
    "61": (90, False), "62": (90, False), "71": (90, False),
    "81": (110, True), "82": (110, True), "83": (110, True), "84": (110, True),
    "85": (110, True), "86": (110, True), "91": (100, True), "92": (100, True),
    "93": (100, True), "94": (100, True), "95": (100, True), "96": (100, True),
    "10": (90, False),
}
VOICES = [
    ("diktor", "Диктор", 0, 1, 5), ("petrovich", "Петрович", 1, 2, 5),
    ("faraon", "Фараон", 2, 3, 5), ("gremlin", "Гремлин", 3, 4, 4),
    ("kingkong", "КингКонг", 4, 5, 5), ("mysh", "Мышь", 5, 6, 5),
    ("elfy", "Эльфы", 6, 7, 5), ("titan", "Титан", 7, 8, 5),
    ("pyero", "Пьеро", 8, 9, 5), ("kapitan", "Капитан", 9, 0, 5),
]


def main() -> int:
    if len(sys.argv) < 2:
        print("usage: make_synthetic_pack.py <pack_dir> [pack_id]", file=sys.stderr)
        return 2
    out = sys.argv[1]
    pack_id = sys.argv[2] if len(sys.argv) > 2 else "full"
    os.makedirs(os.path.join(out, "dicts"), exist_ok=True)
    pcm = bytearray()
    units = []
    phone_groups = {}
    for gi, (g, (a, vowel)) in enumerate(sorted(GROUPS.items())):
        uid = f"{g}0000"
        off = len(pcm)
        pcm += struct.pack("<I", UNIT_SAMPLES)
        for k in range(UNIT_SAMPLES):
            tri = (k * (17 + gi * 3) + gi * 53) % 201 - 100
            if g == "10":
                # closure unit used by the fallback G2P
                s = (((k * 23) % 201) - 100) * 150
            else:
                s = tri * (200 + gi * 4)
            s = max(-32768, min(32767, s))
            pcm += struct.pack("<h", s)
        marks = []
        if vowel:
            marks = [5, 65, 125, 185, 245]
        ent = {"id": uid, "pcm_offset": off, "pcm_samples": UNIT_SAMPLES}
        if marks:
            ent["pitch_marks"] = marks
        units.append(ent)
        phone_groups[g] = {
            "unit": uid, "variants": [uid], "a": a,
            "p1": 3 if vowel else None, "p2": 5 if vowel else None,
            "vowel": vowel, "post_unit": None, "post_a": None,
        }
    with open(os.path.join(out, "voice.pcm"), "wb") as f:
        f.write(pcm)
    dicts = {"stress_base": "dicts/ru_stress_base.tsv"}
    with open(os.path.join(out, "dicts", "ru_stress_base.tsv"), "w", encoding="utf-8") as f:
        f.write("# synthetic stress entries\nприве+т\nми+нус\nплю+с\nсло+во\n")
    allophon = {
        "fill_table": [(128 + (i * 7) % 17) for i in range(104)],
        "pitch_table": [90 + i * 4 for i in range(29)],
        "pitch_index_clamp": [0, 28],
        "timbre_index_offset": -2,
        "speed_base": 15,
        "speed_divisor": 10,
        "internal_rate_hz": 10415.0,
        "output_rate_hz": SR,
        "resample_increment": 10415,
        "resample_modulus": 22050,
        "click_threshold": 100,
        "prd_dedup_min_interval": 30,
        "tail_0x7f_bytes": 2048,
        "clause_pause_internal_bytes": 512,
        "clause_pause_value": 128,
    }
    presets = []
    for vid, name, idx, timbre, speed in VOICES:
        presets.append({
            "index": idx,
            "name_ru": name,
            "aliases": [name.lower(), vid],
            "class_index": idx,
            "class_name": "synthetic",
            "class_bits": {"4322": 0, "4321": 0, "4320": 0},
            "timbre": timbre,
            "speed": speed,
            "detune_pair": [0, 0, 0],
            "engine": "allophon",
            "allophon_timbre_override": None,
            "raw_table_6bytes": [idx, timbre, speed, 0, 0, 0],
            "detune_a": 300,
            "detune_b": 299,
        })
    engine = {
        "format": "tremola-engine/1",
        "notes": ["Synthetic test pack (no speech data)."],
        "allophon": allophon,
        "presets": presets,
        "phone_groups": phone_groups,
        "commands": {"prefix_syntax": "{ command tokens } text"},
    }
    with open(os.path.join(out, "engine.json"), "w", encoding="utf-8") as f:
        json.dump(engine, f, ensure_ascii=False, indent=1)
        f.write("\n")
    manifest = {
        "format": "tremola-pack/1",
        "kind": "voice-pack",
        "encoding": "S16LE mono PCM, 22050 Hz",
        "sample_rate": SR,
        "channels": 1,
        "bits_per_sample": 16,
        "pcm_file": "voice.pcm",
        "pcm_layout": "sequence of blocks: u32le sample_count, then int16le samples",
        "units": units,
        "dictionaries": dicts,
        "provenance": {"voice_data": "synthetic generated waveforms", "kind": "test-only"},
        "engine_file": "engine.json",
    }
    with open(os.path.join(out, "manifest.json"), "w", encoding="utf-8") as f:
        json.dump(manifest, f, ensure_ascii=False, indent=1)
        f.write("\n")
    voices = []
    for vid, name, idx, timbre, speed in VOICES:
        voices.append({
            "id": vid, "name": name, "preset_index": idx,
            "engine": "allophon", "timbre": timbre, "speed": speed,
            "aliases": [name.lower(), vid], "default": vid == "diktor",
        })
    pack = {
        "format": "voicego.tremola.voicepack",
        "version": 1,
        "id": pack_id,
        "name": "Synthetic Tremola Test Pack",
        "engine": "tremola",
        "language": "ru",
        "sample_rate": SR,
        "channels": 1,
        "sample_format": "s16le",
        "bits_per_sample": 16,
        "description": "Synthetic CI test pack with generated waveforms.",
        "manifest_file": "manifest.json",
        "engine_file": "engine.json",
        "pcm_file": "voice.pcm",
        "dictionaries": dicts,
        "voices": voices,
        "default_voice": "diktor",
        "preset_table": [[v[2], v[3], v[4], 0, 0, 0] for v in VOICES],
    }
    with open(os.path.join(out, "pack.json"), "w", encoding="utf-8") as f:
        json.dump(pack, f, ensure_ascii=False, indent=2)
        f.write("\n")
    with open(os.path.join(out, "meta.tsv"), "w", encoding="utf-8", newline="\n") as f:
        f.write(
            f"name\t{pack_id}\nengine\ttremola\nlanguage\tru\n"
            f"sample_rate\t{SR}\nchannels\t1\nsample_format\ts16le\nversion\t0.1.2\n"
            f"voices\t{','.join(v[0] for v in VOICES)}\n"
        )
    print(f"wrote synthetic pack {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
