# Changelog

## 0.1.0 — 2026-12-31

Initial public release of `tremola-tts`.

- Clean-room Rust synthesis engine (`tremola_tts`) with ALLOPHON PSOLA and
  waveform-bank/formant paths behind one external voice-pack loader.
- Clause-incremental streaming synthesis: PCM emitted per clause with
  deterministic chunking, callback/thread cancellation and exact prefix
  guarantees; bulk `synthesize()` collects the same stream.
- Ten character voice presets (`diktor`, `petrovich`, `faraon`, `gremlin`,
  `kingkong`, `mysh`, `elfy`, `titan`, `pyero`, `kapitan`), optional ALLOPHON
  override for any voice, text command blocks `{ Имя }`, `{ Тембр N }`,
  `{ Скорость N }`, `{ Настройка N }` and related aliases.
- Russian frontend: stress lexicon, rules/paradigm tables, OWNDICT rewrite
  and stress rules, numbers, dates, times, abbreviations, Latin
  transliteration and sentence/clause punctuation.
- User stress dictionaries (marked `+`/combining-acute entries or
  `word<TAB>position` columns), file or directory.
- Stable C ABI v1 (`include/tremola_tts.h`, `tremola_tts_*`) with
  size-versioned params, opaque engine/stream handles, panic guards and
  thread-safe cancellation.
- CLI `tremola-tts` with `say`, `render`, `stream`, `cancel`,
  `list voices`, `bench` and `info`.
- Voice pack format v1 (`voicego.tremola.voicepack`), deterministic
  packaging tool, synthetic CI pack generator, clean-room scanner and quality
  gate.
- Performance: byte-level lexicon parser and duplicate-free pack loading
  (~90 ms -> ~33 ms on the reference pack), inlined waveform-bank renderer,
  clause-incremental no-full-buffer streaming; measured ~8,100–17,600x
  realtime for waveform-bank voices across long/short phrases and ~6,400–11,500x
  on the ALLOPHON path (shared host; see docs/QUALITY.md).
