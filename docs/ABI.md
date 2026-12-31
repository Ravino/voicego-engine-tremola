# C ABI v1 (`tremola_tts_*`)

Header: [`include/tremola_tts.h`](../include/tremola_tts.h). Link against
`libtremola_tts.so` or `libtremola_tts.a` produced by `cargo build --release`
or `./scripts/build_ffi.sh`. The shared library has no runtime dependencies
beyond libc/libgcc and exports only `tremola_tts_*` symbols.

## Versioning and errors

- `tremola_tts_abi_version()` returns `1`; `TREMOLA_TTS_ABI_VERSION` in the
  header must match when compiled against this library.
- `tremola_tts_version()` returns the crate version string (static, never
  freed); `tremola_tts_engine_pack_version()` returns the same engine crate
  version for the loaded handle. Version 0.1.1 keeps ABI v1, all struct
  layouts, error codes, streaming/cancellation semantics and exported symbols
  unchanged; it updates ALLOPHON frontend preprocessing and voice-pack fields
  only.
- Return codes: `TREMOLA_TTS_OK` (0), `TREMOLA_TTS_ERR_INVALID` (-1),
  `TREMOLA_TTS_ERR_IO` (-2), `TREMOLA_TTS_ERR_SYNTH` (-3),
  `TREMOLA_TTS_ERR_CANCELLED` (-4), `TREMOLA_TTS_ERR_BUSY` (-5),
  `TREMOLA_TTS_ERR_PANIC` (-6).
- `tremola_tts_last_error()` returns a thread-local message for the last
  failed call on the calling thread; valid until the next FFI call on that
  thread. It is empty after a successful call.
- Every entry point catches Rust panics and reports `TREMOLA_TTS_ERR_PANIC`;
  unwinding never crosses the ABI boundary.

## Parameters and struct size compatibility

`tremola_tts_params` is a plain C struct. Initialize it with
`tremola_tts_params_init()` (1024-sample chunks) or
`tremola_tts_params_init_low_latency()` (256-sample chunks). A NULL `params`
pointer selects defaults.

`struct_size` must be at least `TREMOLA_TTS_PARAMS_MIN_SIZE` (44 bytes: all
fields through `volume`). A smaller prefix is rejected with
`TREMOLA_TTS_ERR_INVALID`. The implementation copies only
`min(struct_size, sizeof(tremola_tts_params))` bytes from the caller and
leaves defaults for fields not fully covered, so callers built against an
older, smaller header still work. Sizes larger than the current v1 struct are
accepted and read using the v1 prefix (future trailing fields are ignored by
this library).

Defaults (init and NULL params): `voice` NULL (pack default `diktor`),
`dict_path` NULL, `timbre` -1, `speed` -1, `rate` 0.0, `pitch` -1,
`volume` -1 (80%), `engine` NULL (`auto`), `chunk_samples` 1024 (low-latency
init: 256), `flags` 0, `reserved[4]` zero.

| Field | Default | Range / meaning |
|---|---|---|
| `struct_size` | `sizeof(struct)` | >= 44; see compatibility above |
| `voice` | NULL | voice id (`diktor`, `petrovich`, `faraon`, `gremlin`, `kingkong`, `mysh`, `elfy`, `titan`, `pyero`, `kapitan`), display name or alias; unknown ids fail `stream_new` with `ERR_INVALID` |
| `dict_path` | NULL | optional user stress dictionary file or directory |
| `timbre` | -1 | -1 = voice preset default; else 0..9, clamped |
| `speed` | -1 | -1 = voice preset default; else 0..9, clamped |
| `rate` | 0.0 | 0.0 uses the discrete speed grid; >0 is a continuous speed multiplier (1.0 normal, 2.0 twice as fast), clamped [0.25, 4.0]; overrides `speed` |
| `pitch` | -1 | -1 = tuning 1000; else 0..100 mapping to tuning = pitch * 20, clamped |
| `volume` | -1 | -1 = 80%; else 0..100 percent, clamped; 0 mutes |
| `engine` | NULL | NULL/`"auto"`: voice preset path; `"allophon"`: force the ALLOPHON PSOLA path for any voice; `"builtin"`: force the waveform-bank path when the pack provides it |
| `chunk_samples` | 1024 / 256 | 0 selects 1024; clamped [64, 65536] |
| `flags` | 0 | must be zero |
| `reserved[4]` | 0 | must be zero |

Text command blocks are applied after the voice preset and parameter
overrides: `{ Петрович }` selects a voice, `{ Тембр N }` sets timbre,
`{ Скорость N }` sets speed (and clears a continuous `rate`), `{ Настройка N }`
sets tuning = N * 20, and the aliases in [DICTIONARIES.md](DICTIONARIES.md)
are accepted.

### Mapping host/plugin rate, pitch and volume

- Native `speed` uses the 0..9 grid; `rate = 1.0` matches `speed = 5`.
- `pitch` is 0..100 (50 = tuning 1000). A host pitch factor 1.0 maps to 50.
- `volume` is 0..100 percent; CLI `--volume` takes a 0.0..1.0 factor
  (default 0.8).

## Handles and lifetimes

- `tremola_tts_engine *` is opaque. `tremola_tts_engine_new(pack_dir, &out)`
  opens a pack directory directly or a parent containing `full/`/`tremola/`;
  NULL/"" searches `TREMOLA_PACK_DIR`, `TREMOLA_PACKS_DIR`, the XDG data path
  `<data>/voicego/engines/tremola/data/{full,tremola}` and local `voices/`.
  `engine_pack_id`, `_pack_name`, `_pack_version` return borrowed strings
  valid while the handle lives. `engine_sample_rate` returns 22050 for the
  reference pack; `engine_voice_count` returns 10.
- `tremola_tts_stream *` holds an internal reference to the engine, so it
  stays valid if the engine handle is freed first. Free every handle once;
  `*_free(NULL)` is a no-op.
- `tremola_tts_list_voices(pack_dir, &json)` returns a JSON array with `id`,
  `name`, `engine`, `timbre`, `speed`, `default` and `aliases` per voice.
  Release the string with `tremola_tts_string_free()`.

## Streaming and cancellation

```c
int tremola_tts_stream_synthesize(tremola_tts_stream *stream,
                                  const char *text_utf8,
                                  tremola_tts_pcm_callback callback,
                                  void *userdata);
void tremola_tts_stream_cancel(tremola_tts_stream *stream);
```

- The callback receives borrowed mono `int16_t` samples at
  `sample_rate` (22050 Hz for the reference pack), valid only during the call.
  Return non-zero to continue or zero to cancel after that chunk.
- Synthesis is clause-incremental: the first chunks are delivered as soon as
  the first clause is rendered; the whole utterance is never buffered.
  Chunks are exactly `chunk_samples` samples except the final chunk. The
  concatenated output is independent of chunk size and deterministic.
- First-callback latency target is <= 50 ms (measured ~0.1–0.9 ms on release
  builds; see [QUALITY.md](QUALITY.md)).
- Cancellation via the callback return value or `tremola_tts_stream_cancel()`
  from another thread stops at the next chunk boundary. A cancelled stream
  emits only complete chunks that form an exact prefix of the full render and
  returns `TREMOLA_TTS_ERR_CANCELLED`.
- `stream_synthesize` resets the stream cancel flag at entry, rejects
  concurrent use of the same stream with `TREMOLA_TTS_ERR_BUSY`, and may be
  reused sequentially after returning.
- `tremola_tts_synthesize()` is a one-shot wrapper (stream new + synthesize +
  free).

## Rust API

The same functionality is available from Rust:

- `Pack::load(dir)`, `Pack::resolve_pack_path(arg)`;
- `Pack::voices()`, `find_voice()`, `preset_for_voice()`, `default_voice_id()`;
- `SynthOptions { voice, timbre, speed, rate, tuning, pitch, reverb, noise,
  volume, chunk_samples, engine, user_stress }` with `EngineChoice::{Auto, Allophon, Builtin}`;
- `Pack::stream(text, opts, &cancel_flag, callback)` returning
  `Result<StreamOutcome, SynthError>`; `StreamOutcome { chunks, samples, cancelled }`;
- `Pack::synthesize(text, opts)` collects the same streaming path;
- `synthesize_internal()` / `synthesize_raw()` expose the internal 8-bit
  streams for diagnostics and tests;
- `load_user_stress(path)` parses a user dictionary file or directory;
- `write_wav(path, sample_rate, samples)`.

## Symbol list

`libtremola_tts.so` exports only:

`tremola_tts_abi_version`, `tremola_tts_version`, `tremola_tts_last_error`,
`tremola_tts_params_init`, `tremola_tts_params_init_low_latency`,
`tremola_tts_engine_new`, `tremola_tts_engine_free`,
`tremola_tts_engine_pack_id`, `tremola_tts_engine_pack_name`,
`tremola_tts_engine_pack_version`, `tremola_tts_engine_sample_rate`,
`tremola_tts_engine_voice_count`, `tremola_tts_list_voices`,
`tremola_tts_string_free`, `tremola_tts_stream_new`,
`tremola_tts_stream_free`, `tremola_tts_stream_synthesize`,
`tremola_tts_stream_cancel`, `tremola_tts_synthesize`.
