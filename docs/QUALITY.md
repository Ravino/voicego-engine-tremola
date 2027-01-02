# Quality, performance and validation

All numbers below were measured on the release build (`cargo build --release
--locked`) with the project-local Rust 1.101.0 toolchain on x86-64 Linux
(2027-01-02 for the 0.1.2 release, same toolchain as 0.1.1). Timings are
single-host figures on a shared host, so absolute
values vary strongly with concurrent load: quiet-host pack load was 32–38 ms
(35.8 ms in the 0.1.2 gate and 38.3 ms in a standalone bench on the full
1.0.2 pack, with `en_front` table parsing included) and gate latency
measurements stayed below 1 ms; under heavy concurrent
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
- **English frontend parity**: the clean-room rule prototype and the Rust
  `en_front` loader/engine agree on all **1,557/1,557** probe-corpus entries
  (exception dictionary words, unknown words, acronyms, contractions,
  ordinals, mixed Russian-English, punctuation, upper/lower case). Against the
  reference-executable corpus, 1,555/1,557 entries match; the two differences
  are intentional clean-room bounded-scan fixes (bucket-leading ordinal rule
  `1st` -> `фё+рст`; stale-memory state after a NUL is not replicated). On the 101 public-layer audio probes the engine WAV output is
  byte-identical to the clean-room prototype for all 101 probes (the prototype
  had 97 exact + 4 output-stage artifacts, 0 mismatches versus local reference
  captures). English input and pre-stressed Cyrillic input render identical
  PCM for `diktor` (ALLOPHON), `petrovich` (built-in) and default voices, and
  the full pack 1.0.2 English audio for phrases such as `Linux music.`,
  `The quick brown fox...`, `unknownword blorptastic qwerty xyzzy.`,
  acronyms, contractions and mixed text is byte-identical to the prototype.
- **Engine exactness**: the completed clean-room prototype and this crate
  produce byte-identical raw and internal PCM for the default voice, all 10
  presets, timbre 0/9, speed 0/9, tuning 600, volume 0.5, command blocks
  (`{ Петрович Тембр9 Скорость0 }`), the 7 public-layer edge probes, rate
  2.0/0.5 and the 7 English vectors (41 vectors total). 41 clean-room golden
  hashes are in `tests/vectors/render_real.tsv` (the 31 prior hashes are
  unchanged; 10 English/rate/allophon rows were appended); they store only
  sample counts and FNV-1a 64-bit digests, no audio. All 41 pass against the
  external 1.0.2 pack; English rows are skipped when a pack lacks `en_front`.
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
load is ~36–38 ms for the full 1.0.2 pack):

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
  loader takes ~36–38 ms on the 1.0.2 pack (35.8 ms gate / 38.3 ms standalone
  bench, including the 246,229-byte `en_front` table parse; 0.1.1 was
  33–36 ms, so the English table adds ~1–2 ms and no streaming or synth
  regression was observed). The synthetic pack loads in ~0.2–0.3 ms.
- 0.1.2 release re-measurement on the full 1.0.2 pack: long-phrase
  `tremola-tts bench --iterations 30` gave 1.13 ms mean synth, 9,439× RTF and
  0.55 ms first chunk; `tools/gate.py` long-phrase chunked runs gave
  6,964–8,259× RTF with first chunks 0.50–0.60 ms across chunk sizes
  256/1024/4096, all within the 0.1.1 ranges and under the 50 ms ceiling.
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
  **33 tests passed** — 19 library unit tests (pack/format, stress/OWNDICT,
  command blocks, built-in frontend, frontend fixtures, public-layer
  preprocessing/Latin audio equivalences, English exception dictionary/ruleset
  and audio parity, and edge-stage records), 6 controls tests, 6 streaming
  tests, 2 vector tests (41 synthetic vectors + 41 real reference-pack
  vectors).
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
  `2a3e11b7d2400aa61cef1d748b76fbf39e3cd10f124528de85fcc9aa3f8277fa`
  (unchanged from 1.0.0/1.0.1); 10 voice presets, 10x6 preset table, 7 TSV
  dictionary files plus `dicts/en_front.bin`, frontend tables and built-in
  banks present;
- unpacked payload 6,044,373 bytes over 15 files;
  `frontend_tables.json` 13,786 bytes with `upper_alphabet`;
  `dicts/en_front.bin` 246,229 bytes (`TREMENF1` v1 English frontend table);
  pack manifest summary reports `has_en_front:true`;
- archive `tremola-voice-full-1.0.2.tar.gz`: 1,423,419 bytes, SHA-256
  `f7ac3411d22748f6a1ac47e3068769dd421327149bbdc2941eedb314a9bd69d3`.

The synthetic pack has 51 units (51 canonical groups), 32,844-byte PCM and
passes the same structural checks.

## Known limitations

- The full voice pack is external, non-public data; tests and CI use the
  synthetic pack unless `TREMOLA_TEST_PACK` is supplied. The synthetic pack
  produces non-speech waveforms and has no built-in/frontend tables, so it
  exercises the ALLOPHON record path, not the packed frontend or built-in
  renderer.
- ALLOPHON-frontend parity, public-layer probes, English ruleset parity and
  41 golden vectors were validated against local reference material and the
  clean-room prototype; no
  listening test or third-party subjective evaluation was performed.
- The English exception dictionary/ruleset is carried only by voice pack
  1.0.2 and newer (`dicts/en_front.bin`); synthetic and older 1.0.0/1.0.1
  packs fall back to the clean-room shared word table and letter/digraph
  fallback. Clean-room evaluation uses bounded rule scans (bucket start is a
  left terminator) and input-sized conversion buffers, so it deliberately
  fixes boundary cases and does not reproduce stale-buffer artifacts of the
  legacy reference executable.
- Performance figures are single-host x86-64 measurements; arm64 numbers are
  produced by the release workflow and are not measured locally.
- Input normalisation (numbers, abbreviations, Latin) differs between the
  ALLOPHON frontend and the built-in G2P path as documented in
  [DICTIONARIES.md](DICTIONARIES.md); there is no language switching, SSML or
  multi-speaker mixing beyond the voice presets.
