# Quality, performance and validation

All numbers below were measured on the release build (`cargo build --release
--locked`) with the project-local Rust 1.101.0 toolchain on x86-64 Linux
(2026-12-31). Timings are single-host figures on a shared host, so absolute
values vary strongly with concurrent load: quiet-host pack load was 32–36 ms
and gate latency measurements stayed below 1 ms; under heavy concurrent
compilation (load average ~26) the same binary measured up to ~0.8 s pack
load and ~1,800× RTF, while first-chunk latency still stayed under 1 ms.
The figures below are quiet-host measurements; the 50 ms first-chunk ceiling
has a wide margin in every run.

## Correctness and parity

- **ALLOPHON frontend record parity** (local/private reference records, not
  shipped): 8/8 base phrases exact and **67/67 extended/edge phrases,
  1079/1079 records exact** (23 stressed phrases and 44 raw edge phrases:
  questions of types 1/2, clitics, particles, preposition chains,
  numbers/dates/times, abbreviations, `ё`, multi-clause, uppercase/acronyms,
  `Бог`, `=`/`+`, digit-token and numeric-hyphen stages). The fixture test
  runs when `TREMOLA_REF_RECORDS` points at the local record file; it is
  skipped otherwise.
- **Public-layer audio parity** (local/private reference captures, not
  shipped): 101 probes compared at the internal-stream level give **97 exact,
  4 output-stage silence/phase artifacts, 0 mismatches**; the 4 artifact rows
  are output-stage phase/silence bytes and the engine streams are exact.
- **Engine exactness**: the completed clean-room prototype and this crate
  produce byte-identical raw and internal PCM for the default voice, all 10
  presets, timbre 0/9, speed 0/9, tuning 600, volume 0.5, command blocks
  (`{ Петрович Тембр9 Скорость0 }`) and the 7 public-layer edge probes (31
  vectors total). 31 clean-room golden hashes from that validation are in
  `tests/vectors/render_real.tsv`; they store only sample counts and FNV-1a
  64-bit digests, no audio. All 31 pass against the external pack.
- **Determinism**: repeated renders, chunk-size variants (64, 256, 512, 1024,
  4096) and cancelled prefixes produce identical PCM. All arithmetic is
  integer/scalar and independent of threading.
- **Controls**: all 10 voice ids render distinct or preset-defined audio;
  unknown voices fail with `Invalid`/`ERR_INVALID`; timbre, speed, continuous
  rate, pitch/tuning, volume (including mute) and engine override behave as
  documented and change output; `rate` scales duration monotonically; text
  commands override caller parameters; user dictionaries change the stressed
  vowel and PCM.
- **Synthetic fallback**: `scripts/make_synthetic_pack.py` builds a 51-unit,
  32,844-byte PCM, generated non-speech pack with 10 presets; tests, the C
  ABI smoke test and `tools/gate.py` run against it in CI with no voice data.

## Streaming latency and cancellation

Streaming is clause-incremental: the frontend emits clauses, each clause is
rendered and passed through the stateful output stage, and complete chunks
are delivered immediately. The whole utterance is never buffered.

Measured first-callback latency from synthesis start (pack load excluded; pack
load is ~33–36 ms for the full pack):

| Path | Text | Chunk | First chunk | Target |
|---|---|---:|---:|---:|
| CLI `stream` / `tools/gate.py` | short phrase | 1102 (50 ms) | 0.06–0.18 ms | <= 50 ms |
| CLI `stream` / `tools/gate.py` | long multi-clause | 1102 | 0.11–0.76 ms | <= 50 ms |
| Rust streaming test | long multi-clause | 256 | asserted <= 50 ms (measured < 1 ms) | <= 50 ms |
| C ABI `abi_smoke` | long multi-clause | 1024 | 0.09–0.85 ms | <= 50 ms |
| CLI `bench` | short phrase, 100 iters | 1102 | 0.10–0.18 ms | <= 50 ms |
| CLI `bench` | long phrase, 50 iters | 1102 | 0.37–0.54 ms | <= 50 ms |

- `tools/gate.py` asserts the first chunk arrives in <= 50 ms and that the
  concatenated streaming output equals the bulk render for chunk sizes 256,
  1024 and 4096 on short and long text.
- Cancellation after 1, 2, 3 and 5 chunks yields exactly the corresponding
  complete-chunk prefix of the full render (same PCM bytes), returns
  `cancelled=true` / `ERR_CANCELLED`, and supports callback-return, atomic
  flag set inside the callback, pre-cancelled flags and cross-thread
  `tremola_tts_stream_cancel()`.
- `tremola_tts_synthesize()` is implemented through the same streaming path
  (collecting chunks), so bulk and streaming output cannot diverge.

## Renderer performance

Measured with `tremola-tts bench` (release build, mean over iterations, output
is the WAV-rendered reference text; RTF = audio duration / synthesis time):

| Engine / case | Samples | Audio | Mean synth | RTF |
|---|---:|---:|---:|---:|
| Built-in, short phrase (`diktor`/`petrovich`/`gremlin`), 100 iters | 41.7k–48.1k | 1.9–2.2 s | 0.11–0.17 ms | 12,950–17,630× |
| Built-in, long phrase, 10 voices, 50 iters | 235.9k–282.9k | 10.7–12.8 s | 0.93–1.51 ms | 8,100–11,480× |
| ALLOPHON (`diktor` default), long phrase, 50 iters | 235.9k | 10.7 s | 0.93 ms | 11,480× |
| Synthetic pack, 100 iters | 157.2k | 7.1 s | 0.61 ms | 11,760× |

- The target of >= 8,000× real-time for the built-in path is met across all
  ten voices on the long phrase (minimum 8,100×, median ~8,500×) and short
  phrases (12,950–17,630×).
- Pack load: the prototype loaded the full pack in ~90 ms; the production
  loader takes ~33–36 ms (median ~34 ms; one loaded-host spike at 72 ms).
  The synthetic pack loads in ~0.34 ms.
- Compared with the prototype (~1–3 ms per short/long phrase one-shot),
  in-process synthesis is ~0.1–0.17 ms for a short phrase and ~0.9–1.5 ms
  for a long multi-clause phrase.

Optimizations applied while keeping byte-identical output:

1. **Byte-level stress TSV loader** with inline UTF-8 Cyrillic lowercasing and
   vowel detection (no per-line allocation or Unicode case tables); dictionary
   tables are parsed once at pack load and reused by every stream on the
   engine handle.
2. **Single-pass PCM loading**: unit samples are read once and converted to
   the internal 8-bit payload; pitch marks are kept as the `u16` slice from
   the manifest; duplicate copies of the bank are avoided.
3. **Clause-incremental frontend and streaming**: clauses are produced and
   rendered one at a time; the output resampler/low-pass and emitter preserve
   phase across chunks, and `synthesize()` collects the streaming result
   instead of duplicating the pipeline.
4. **Allocation discipline**: built-in clause output is preallocated to its
   estimated length; pause buffers are built once per call/stream; scratch
   buffers are reused across clauses; hot small helpers in the built-in
   renderer are marked `#[inline(always)]`.
5. **No SIMD dependency**: the hot paths are compact integer loops; the
   scalar implementation is architecture-independent and bit-exact. There is
   no runtime dispatch or architecture-specific code.

## Test inventory

- `cargo test --release --locked` (with a real pack and the synthetic pack):
  **32 tests passed** — 18 library unit tests (pack/format, stress/OWNDICT,
  command blocks, built-in frontend, frontend fixtures, public-layer
  preprocessing/Latin audio equivalences and edge-stage records), 6 controls
  tests, 6 streaming tests, 2 vector tests (34 synthetic vectors + 31 real
  reference-pack vectors).
  Unit tests that require a real pack skip cleanly when `TREMOLA_TEST_PACK`
  is unset; environment variable names: `TREMOLA_TEST_PACK`,
  `TREMOLA_SYNTHETIC_TEST_PACK`, `TREMOLA_REF_RECORDS`.
- `tools/gate.py --pack DIR`: **60 checks** covering the 10 voice ids and
  rendering, stream/bulk equality at chunk sizes 256/1024/4096, chunk counts,
  first-chunk latency, cancel prefix equality at 1/2/3/5 chunks, determinism,
  control changes, rate duration scaling, command voice equivalence,
  dictionary change, `info` and `bench`. Passes on the synthetic pack and the
  full reference pack.
- `scripts/ffi_c_test.sh PACK`: C ABI smoke test (`tests/c/abi_smoke.c`)
  covering ABI/version, defaults, low-latency init, metadata, voice listing,
  error paths, 50 ms first callback, chunk-size invariance (64/256/1024),
  callback/flag/thread cancellation prefixes, nested BUSY, all controls,
  10 voices, engine override, commands, dictionary change, legacy 44-byte
  struct prefix compatibility, small struct rejection, unknown voice and
  last-error handling. `abi_smoke ok` on both packs.
- `scripts/check_clean.py`: repository and pack metadata scan for legacy
  names and private redistribution wording.
- `scripts/gate.sh`: runs fmt, clippy, release build, synthetic pack, tests,
  clean scan, C ABI build + smoke on both packs, quality gate on both packs,
  `ldd`/`nm` checks on `libtremola_tts.so` (only libc/libgcc/vdso/ld
  dependencies; only `tremola_tts_*` exported text symbols), and
  deterministic dry runs of both the engine release bundle and the voice pack
  archive.

## Pack integrity

The full reference pack (release asset only, not in git):

- 642 units (566 with pitch marks), `voice.pcm` 1,767,562 bytes, SHA-256
  `2a3e11b7d2400aa61cef1d748b76fbf39e3cd10f124528de85fcc9aa3f8277fa`;
  10 voice presets, 10x6 preset table, 7 dictionary files, frontend tables
  and built-in banks present;
- unpacked payload 5,797,974 bytes over 14 files;
  `frontend_tables.json` 13,786 bytes with `upper_alphabet`;
- archive `tremola-voice-full-1.0.1.tar.gz`: 1,328,951 bytes, SHA-256
  `d5889a67931f1e3ff981f35daff7e7592ff68cae1bca659d78e32593207e2c37`.

The synthetic pack has 51 units (51 canonical groups), 32,844-byte PCM and
passes the same structural checks.

## Known limitations

- The full voice pack is external, non-public data; tests and CI use the
  synthetic pack unless `TREMOLA_TEST_PACK` is supplied. The synthetic pack
  produces non-speech waveforms and has no built-in/frontend tables, so it
  exercises the ALLOPHON record path, not the packed frontend or built-in
  renderer.
- ALLOPHON-frontend parity, public-layer probes and 31 golden vectors were
  validated against local reference material and the clean-room prototype; no
  listening test or third-party subjective evaluation was performed.
- The full external English exception dictionary/ruleset for Latin text is
  not ported; unknown English words use the clean-room shared word table and
  letter/digraph fallback and can differ in stress or pronunciation. The
  shared table covers common probe words (`hello`, `world`, `test`, `speech`,
  `linux`, `music`, `voice`, `system`, `fun`, `sun`, and others).
- Performance figures are single-host x86-64 measurements; arm64 numbers are
  produced by the release workflow and are not measured locally.
- Input normalisation (numbers, abbreviations, Latin) differs between the
  ALLOPHON frontend and the built-in G2P path as documented in
  [DICTIONARIES.md](DICTIONARIES.md); there is no language switching, SSML or
  multi-speaker mixing beyond the voice presets.
