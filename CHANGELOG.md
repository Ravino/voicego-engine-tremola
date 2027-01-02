# Changelog

## 0.1.2 — 2027-01-02

Full clean-room English exception dictionary and contextual ruleset, refreshed
voice pack.

- Pack-loaded English frontend table (`en_front`, `dicts/en_front.bin`,
  little-endian magic `TREMENF1`): 26 exception dictionary buckets (9,894
  entries), 27 contextual rule buckets (A-Z plus default), 85-entry
  phoneme-to-Cyrillic conversion table, 18 default stress pairs and character
  flag tables. `src/en_front.rs` parses the table once at pack load and
  evaluates exception lookups, contextual rules with left/right conditions,
  default stress insertion and phoneme conversion.
- ASCII English spans are translated to pre-stressed Cyrillic while preserving
  Cyrillic text, clause punctuation and edge separators; spans cover multi-word
  phrases, contractions/apostrophes, hyphens, slash/ampersand/plus and mixed
  Russian-English input. Both the ALLOPHON and built-in paths use the table
  when present; synthetic and older packs retain the shared word-table and
  letter/digraph fallback.
- Clean-room evaluation is bounded by the table blobs (no reads past bucket
  ends), treats a bucket start as a left terminator (so the leading ordinal
  rule gives `1st` -> `фё+рст`) and sizes phoneme conversion buffers from the
  input instead of relying on fixed small caps or stale memory.
- Voice pack 1.0.2 adds `dicts/en_front.bin` (246,229 bytes) and bumps
  `meta.tsv` to `1.0.2`; all 15 pack members are deterministic, while
  `voice.pcm`, voice presets, banks and the seven TSV dictionaries are
  unchanged. Pack archive is `tremola-voice-full-1.0.2.tar.gz`.
- Tests and parity: new English frontend unit test and 7 synthetic + 10 real
  golden vectors; differential check against the clean-room rule prototype on
  a 1,557-entry probe corpus (1,555 exact, 2 intentional bounded-scan fixes),
  101/101 public-layer audio probes byte-identical to the prototype, and
  English/builtin pre-stressed input audio equivalences. C ABI v1, streaming,
  cancellation and chunked output contracts are unchanged.

## 0.1.1 — 2026-12-31

Public-layer frontend/audio patch and refreshed voice pack.

- ALLOPHON frontend now applies the full public-layer preprocessing before
  record generation: CP1251 character map (`=`/quotes/parens to comma, `'` to
  stress marker, unsupported bytes collapse), Latin transliteration through a
  shared clean-room word table and letter/digraph fallback, stress tokenizer
  with explicit `+` validation, numeric-comma rule, default terminal comma,
  `=`/`+` expansion, uppercase/acronym/letter-name stage, `Бог` voicing
  rewrite, digit-token blanking and numeric-hyphen clause split.
- Empty clauses between repeated clause punctuation are preserved on the
  public frontend path and emit inter-clause pauses; trailing empty clauses
  are trimmed. Whitespace/comma-only and digit-only lines render silence.
- Engine fixes: grain-extension sum-rate check for terminal-clause prosody,
  pitch-mark dedup preserving the reference loop order, and bounded
  source-tail copying with 0x80 padding.
- Waveform-bank frontend shares the Latin transliteration word table and
  letter-context rules.
- Voice pack 1.0.1: `frontend_tables.json` exports `upper_alphabet`; refreshed
  dictionary metadata and pack version fields. Pack archive is
  `tremola-voice-full-1.0.1.tar.gz`.
- C ABI v1, streaming, cancellation and chunked output contracts are
  unchanged; the C ABI smoke test and quality gate pass on synthetic and full
  packs (32 tests, 60 gate checks, 67/67 record parity phrases / 1079/1079
  records, 101/101 public-layer audio probes with 0 mismatches).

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
