# tremola-tts

Tremola is an independent, clean-room Russian speech synthesis engine written
in Rust (standard library plus `serde`/`serde_json`). It ships an ALLOPHON
PSOLA grain synthesis path with a hand-written frontend and a waveform-bank /
formant synthesis path used by ten character voice presets. Voice data is
external: the crate contains no voice samples and no proprietary tables.

The engine is built around clause-incremental streaming: PCM is emitted as
each clause is synthesized instead of buffering the whole utterance. The
same code path backs the Rust API, the C ABI (`tremola_tts_*`) and the CLI.

English/Latin text is handled by a clean-room exception dictionary and
contextual ruleset loaded from the voice pack's optional `dicts/en_front.bin`
table (full pack 1.0.2 and newer). Packs without the table use the built-in
word-table and letter/digraph fallback.

## Voice presets

| id | Display name | Default path |
|---|---|---|
| `diktor` | Диктор | ALLOPHON PSOLA |
| `petrovich` | Петрович | waveform bank |
| `faraon` | Фараон | waveform bank |
| `gremlin` | Гремлин | waveform bank |
| `kingkong` | КингКонг | waveform bank |
| `mysh` | Мышь | waveform bank |
| `elfy` | Эльфы | waveform bank |
| `titan` | Титан | waveform bank |
| `pyero` | Пьеро | waveform bank |
| `kapitan` | Капитан | waveform bank |

The selected voice preset supplies its timbre, speed, voice class and engine
path. Any preset can also be forced onto the ALLOPHON path with
`--engine allophon` / `params.engine = "allophon"` (and onto the waveform-bank
path with `"builtin"` when the pack provides those tables).

## Building

Rust 1.101 or newer (edition 2021):

```sh
cargo build --release --locked
./scripts/build_ffi.sh --locked     # stages dist/{lib,include,bin}
```

`dist/lib/libtremola_tts.a`, `dist/lib/libtremola_tts.so`, `include/tremola_tts.h`,
the CLI `tremola-tts` and the C header are produced. The shared library only
depends on libc/libgcc and exports only `tremola_tts_*` symbols.

## CLI

A voice pack directory is required at runtime (see
[docs/VOICE_PACKS.md](docs/VOICE_PACKS.md)):

```sh
tremola-tts info --pack /path/to/pack --presets
tremola-tts list voices --pack /path/to/pack
tremola-tts render --pack /path/to/pack --text "Привет, мир!" --out out.wav
tremola-tts say --pack /path/to/pack --voice petrovich --text "Привет, мир!" --out out.wav
tremola-tts stream --pack /path/to/pack --text "Длинный текст..." --chunk 1024 --out out.wav
tremola-tts stream --pack /path/to/pack --text "Длинный текст..." --chunk 1024 --cancel-after-chunks 3 --out partial.wav
tremola-tts cancel --pack /path/to/pack --text "Длинный текст..." --cancel-after-chunks 2
tremola-tts bench --pack /path/to/pack --iterations 50
```

`--chunk N` sets the callback chunk in samples (`--chunk-ms MS` is also
accepted; default is 1102 samples = 50 ms). Text commands compatible with the
voice command blocks are accepted inside the text, for example
`{ Петрович }`, `{ Тембр 9 }`, `{ Скорость 0 }`, `{ Настройка 50 }`.
A user stress dictionary can be passed with `--dict FILE` (file or directory).

`--pack` may be omitted when `TREMOLA_PACK_DIR` is set.

## Streaming and cancellation

- `Pack::stream` / `tremola_tts_stream_synthesize` deliver chunks as each
  clause is rendered; the concatenated PCM is independent of chunk size and
  identical to the bulk render.
- Returning `0` from the C callback or calling `tremola_tts_stream_cancel`
  from another thread stops at the next chunk boundary. Every emitted chunk
  is an exact prefix of the full render; cancelled runs return
  `TREMOLA_TTS_ERR_CANCELLED` and the Rust `StreamOutcome` has
  `cancelled = true`.
- First-chunk latency is well under the 50 ms target (~0.1–0.8 ms measured on
  a release build, excluding pack load; see [docs/QUALITY.md](docs/QUALITY.md)).

## C ABI

Include [`include/tremola_tts.h`](include/tremola_tts.h), link
`libtremola_tts.a` or `libtremola_tts.so`. The header defines the opaque
engine/stream handles, a size-versioned `tremola_tts_params` struct, voice
selection, timbre/speed/rate/pitch/volume/tuning controls, dictionary path,
ALLOPHON/builtin engine override, streaming callbacks and thread-safe cancel.
See [docs/ABI.md](docs/ABI.md) for all fields, defaults, lifetimes and error
codes, and [docs/DICTIONARIES.md](docs/DICTIONARIES.md) for text/dictionary
semantics.

## Repository layout

```text
src/             engine library and CLI (lib.rs, front.rs, front_tables.rs,
                 en_front.rs, seg8.rs, engine.rs, builtin.rs, builtin_front.rs,
                 ffi.rs, main.rs)
include/         tremola_tts.h (C ABI v1)
docs/            ABI, voice packs, dictionaries, provenance, quality, packaging
scripts/         build_ffi.sh, gate.sh, ffi_c_test.sh, packaging, clean scan
tools/           gate.py, package_voice_pack.py, gen_vectors.py
tests/           integration tests, C ABI smoke test, deterministic vectors
configs/         example plugin configuration
```

## Testing

```sh
./scripts/gate.sh
TREMOLA_TEST_PACK=/path/to/pack ./scripts/gate.sh
```

Without `TREMOLA_TEST_PACK` the gate builds a deterministic synthetic pack
(`scripts/make_synthetic_pack.py`) and runs all CLI/C ABI/streaming checks on
it. With a real pack it additionally runs the full frontend unit tests
(including the English dictionary/ruleset test when the pack provides
`dicts/en_front.bin`), the golden PCM vector tests and the real-pack quality
gate. No voice audio,
golden captures or proprietary data are stored in this repository.

## License

Dual-licensed under MIT OR Apache-2.0 (`LICENSE`, `LICENSE-MIT`,
`LICENSE-APACHE`). Voice pack data distributed separately retains its own
terms; see [docs/PROVENANCE.md](docs/PROVENANCE.md) and
[docs/PACKAGING.md](docs/PACKAGING.md).
