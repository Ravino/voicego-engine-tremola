# Dictionaries, commands and text rules

Tremola has two synthesis paths and each has a text frontend:

- **ALLOPHON frontend** (`frontend_tables.json` in the pack): public-layer
  preprocessing (lowercase, Latin transliteration, stress marking, CP1251
  character mapping, numeric-comma and terminal-comma rules), then clause
  split, abbreviation expansion, uppercase/letter-name and `=`/`+` stages,
  number expansion, hyphen and clitic handling, voicing/reduction tables, and
  seg8 record generation.
- **Waveform-bank / formant frontend** (`builtin` tables in `engine.json`):
  tokenisation into clauses, Latin transliteration, stress selection,
  table-driven G2P and table-driven number reading.

Both paths share the pack stress tables, the OWNDICT rewrite pass, command
blocks and the optional user dictionary overlay. When a pack has no
`frontend_tables.json` the ALLOPHON path falls back to the record-based
frontend in `lib.rs`; when it has no built-in tables every voice uses the
ALLOPHON path.

## Voice command blocks

Command blocks are written in the text as `{ ... }` and are removed before
synthesis. They are parsed after the voice preset and API/CLI parameter
overrides, so a block wins over `voice`/`timbre`/`speed`/etc. from the caller.
Tokens are case-insensitive and may be separated by whitespace, commas or
semicolons; a numeric argument may be attached (`Тембр9`, `Speed0`) or be the
next token.

| Token | Effect |
|---|---|
| Voice name (`{ Диктор }`, `{ Петрович }`, ...) or id | Applies that voice preset (timbre, speed, class bits, detune pair, engine path) |
| `Тембр N` / `Timbre N` | `timbre = N mod 10` (0..9) |
| `Скорость N` / `Speed N` / `Temp N` / `Темп N` | `speed = N mod 10` (0..9) and clears a continuous `rate` |
| `Мелод N` / `Melod N` / `Detune N` / `Мелодия N` | Selects a detune pair for the built-in path (0,1: 300/299; 2: 200/199; 3: 100/99; 4: 30/29; 5: 20/19; 6: 1/2; 7: 1/4; 8: 1/1; 9: 300/299) |
| `Эхо N` / `Reverb N` / `Реверб N` / `Реверберация N` | `reverb = N` |
| `Выборфильтра N` / `Noise N` / `Фильтр N` | `noise = N` (filter mode on the built-in path) |
| `Настройка N` / `Tuning N` / `Высота N` | `tuning = (N mod 101) * 20` (50 = 1000, neutral) |
| `Male`/`Мужской`/`Мужчина`, `Female`/`Женский`/`Женщина`, `Giant`/`Великан`/`Гигант`, `Large`/`Тёща`/`Теща`, `Boy`/`Мальчик`/`Пацан`, `Girl`/`Девочка` | Sets the voice-class bits directly |

An unknown block token is ignored. A block with no closing `}` consumes the
rest of the text. Command parsing is available as `Pack::parse_commands` /
`parse_commands_from` in Rust and is applied automatically by all synthesis
entry points.

## User stress dictionary (`--dict`, `dict_path`)

The Rust API accepts `SynthOptions::user_stress` (a map built with
`load_user_stress`), the CLI accepts `--dict PATH`, and the C ABI accepts
`params.dict_path`. A path may be a file or a directory; a directory reads
all regular files ending in `.tsv`, `.txt` or `.dict` in sorted filename
order. Missing or unreadable paths return an error (`ERR_IO` / `Io`).

Supported line formats (UTF-8, comments start with `#`):

```text
# marked stress: '+' after the stressed vowel, or U+0301 after it
приве+т
приве́т

# positional form: word<TAB>1-based vowel ordinal
привет	2
```

- Marked stress lines allow only Cyrillic letters plus one `+` or U+0301; the
  word is lowercased. If a line starts with a letter not followed by `+`, the
  tab-separated second column is parsed as a 1-based vowel ordinal (`1` =
  first vowel).
- Positional lines accept a Cyrillic word (lowercased) and a positive
  integer; invalid lines are ignored.
- Later entries for the same word overwrite earlier ones.

Precedence for stress selection on a word (highest first):

1. explicit stress mark in the input text (`+` or U+0301), or `ё` where the
   path treats it as inherently stressed; on the ALLOPHON path a `+` is valid
   only next to a vowel (a consonant-only `+` is ignored for dictionary lookup
   but preserved in the output text, where the frontend discards it);
2. the user dictionary overlay (`user_stress` / `--dict` / `dict_path`);
3. pack `owndict_stress.tsv` exact entries, then longest matching prefix;
4. pack stress tables (`stress_base`, `stress_dict`, `stress_extra`, looking
   up the lowercase word, and its `ё`→`е` spelling as a fallback);
5. RULES paradigm stress (`stress_c3` category/paradigm plus
   `rules_blocks` endings) for inflected forms;
6. the first `ё` in the word;
7. morphological ending-stem fallback (built-in frontend);
8. for words with two or more vowels and no other evidence, the last vowel
   (ALLOPHON path) or the last vowel (built-in frontend).

The user overlay is applied consistently in both frontends, in the ALLOPHON
fallback frontend and in the root-letter phones of built-in clauses, so a
dictionary entry changes the rendered PCM and, for built-in clauses, the
stress mark passed to G2P.

## Pack dictionaries (inside a voice pack)

All dictionary files are optional and listed in `pack.json.dictionaries` and
`manifest.json.dictionaries`. The loader also probes the default `dicts/`
and pack-root names when a mapping is absent. All are UTF-8 TSV.

| Key / default file | Format | Role and load order |
|---|---|---|
| `stress_base` / `dicts/ru_stress_base.tsv` | `сло+во` (one per line) | Base stress table; loaded first and overwrites duplicates |
| `stress_dict` / `dicts/ru_stress_dict.tsv` | `сло+во` | Large stress lexicon; loaded second with **first-wins** semantics (lowest vowel ordinal wins for homographs) |
| `stress_extra` / `dicts/ru_stress_extra.tsv` | `сло+во` | Curated overlays; loaded after the lexicon and overwrites entries |
| `stress_c3` / `dicts/ru_stress_c3.tsv` | `word<TAB>1-based stress<TAB>category<TAB>paradigm` | Marks the paradigm id used by RULES (`NOUN`, `VERB`, `NUMERAL`; `ADJECTIV` rows are ignored) |
| `rules_blocks` / `dicts/ru_rules_blocks.tsv` | `category<TAB>block<TAB>ending...` | Ending tables; `<`/`>` shift the base stress by -1/+1 vowel, `|` is an empty slot |
| `owndict` / `dicts/owndict_yo.tsv` | `key<TAB>replacement` | Whole-word, case-insensitive rewrite (for example `желтый` -> `жёлтый`), applied to speech text before synthesis |
| `owndict_stress` / `dicts/owndict_stress.tsv` | `kind<TAB>1-based position<TAB>word` | `kind 1` exact and `kind 2` prefix stress at a 1-based **character** position that must point at a vowel; longest prefix wins |

Notes:

- In marked-stress files (`stress_base`, `stress_dict`, `stress_extra`),
  the stress marker is a `+` or U+0301 after a vowel; uppercase Cyrillic is
  lowercased; only Cyrillic letters and the marker are accepted on a line.
  Loader input is validated with a fast byte-level UTF-8 parser.
- `owndict` is applied once to the speech text after command blocks are
  removed. It walks alphabetic runs (`а-я`, `А-Я`, `ё`, `Ё`, ASCII letters),
  replacing a whole lowercased token when present in the map, and preserves
  all other characters, punctuation and spacing.
- `rule_stress` tries `NOUN`, `VERB`, `NUMERAL` in that order, searching
  suffixes up to 6 characters, preferring a `stress_c3` match, then longer
  suffixes, longer base endings and earlier table columns.

## Numbers, dates and abbreviations

- **ALLOPHON frontend**: digit runs are expanded by the seg7 reader in
  `front.rs` into stressed Russian cardinal words (leading zeros are read
  digit by digit; thousands are feminine; scales use correct plural forms).
  The public-layer preprocessor maps CP1251/UTF-8 input to the frontend byte
  set, drops a numeric run immediately before a comma (`2, 3.` -> `, 3.`),
  and appends a default terminal comma when the line has no `. , ! ? : ;`
  terminal. Within a clause a digit token is blanked through the next space
  or `.` and replaced by the expansion of its leading digit run (`1А.` reads
  `1` only); a hyphen directly after a kept digit ends the clause (`1-й.`),
  resetting the abbreviation scan. Repeated clause punctuation preserves an
  empty clause and therefore emits an additional inter-clause pause
  (`а,,б.`); trailing empty clauses are trimmed. Whitespace-only, comma-only
  and digit-only lines (for example `2`) render no audio. Punctuation
  therefore also splits dates and dotted forms into clauses where the
  abbreviation pass does not match.
- **Record-based ALLOPHON fallback**: digit runs are expanded by
  `number_to_words` (thousands/millions/billions, feminine thousands, plural
  forms). Punctuation splits clauses; Latin letters and other unsupported
  characters are skipped except digits and Cyrillic.
- **Built-in frontend**: a whole token consisting only of ASCII digits is
  passed through the table-driven number reader (`ord163`) before G2P; a
  7-digit token is read in 3+2+2 groups (phone-number style). Digits embedded
  in other tokens follow the normal token/G2P path. Punctuation maps to
  separator phone codes and terminates a clause (`,` `-` `(` `)` quotes ->
  neutral separator, `?`, `.`, `!`, `;`, `:`, `—` treated separately).
- **Abbreviations (ALLOPHON frontend)**: `frontend_tables.json` supplies
  abbreviation source prefixes and replacement strings (for example `т.`,
  `гор.`, `пос.`, `гр.`, `г.`, `др.` and the dotted forms `т.д.`, `т.е.`,
  `т.к.`, `т.п.`). A lowercase word before `.` matching a source prefix is
  replaced; an uppercase word before `.` is left intact. No abbreviation
  expansion is done by the built-in frontend.
- **Hyphens and clitics (ALLOPHON frontend)**: hyphenated words listed in
  the frontend tables are rewritten with stress offsets; leading-hyphen
  particles (`либо`, `то`, `нибудь`, `таки`, `ка`, `де`) merge into the
  preceding word. These are table-driven and packed with the pack.

## Public-layer preprocessing (ALLOPHON)

Before the seg12/seg4/seg7 frontend, the ALLOPHON path applies the
public-layer preprocessing that matches the reference audio layer:

- **Character map**: Cyrillic uppercase lowercases; `=`, quotes and parens
  become `,`; `'` becomes the `+` stress marker; `. , ! ? : + ; / > < # \`,
  digits and ASCII letters are kept; other ASCII punctuation becomes `,`;
  unsupported bytes collapse to one space; a hyphen between a digit and a
  letter (`1-й`) is dropped and other hyphens become spaces.
- **Stress tokenizer**: whitespace and `. , ! ? : ; -` terminate a dictionary
  lookup token, so attached `=`/ellipsis/quotes suppress dictionary stress;
  valid explicit `+` (next to a vowel) is preserved.
- **`=` / `+` expansion** in seg4: `=` becomes ` равно+ ` and a `+` after a
  space/digit or before a digit becomes ` плю+с ` (a `+` between consonants
  is a stress marker and is not expanded).
- **Uppercase / letter names**: `upper_alphabet` (or the lowercase-derived
  fallback) drives letter-name expansion for acronym runs, capitals before
  capitals/digits, capitals after an expanded capital and standalone capitals
  before `.`; otherwise capitals lowercase. `Бог` is a special exact rewrite:
  its final `г` becomes voiced `х` before a space or `.` (`Бог.` -> `Бох.`),
  otherwise the ASCII `h` marker (`Бога.` -> `Боhа.`).
- **Terminal rule**: a line with no clause punctuation gets a trailing `,`
  before the frontend, matching the terminal reference behavior; the `ё`
  clause-final marker expands to `йо+`.

## Latin and other non-Cyrillic text

The engine has two English frontends that share the same transliteration
pipeline:

- **Pack English frontend (`en_front`)**: when the pack provides
  `dicts/en_front.bin` (logical dictionary key `en_front`; full pack 1.0.2
  and newer), ASCII English spans are translated before synthesis on both the
  ALLOPHON and built-in paths. The binary table carries 26 exception
  dictionary buckets (A-Z, 9,894 entries), 27 contextual rule buckets (A-Z
  plus a default bucket), an 85-entry phoneme-to-Cyrillic conversion table, 18
  default stress pairs and 256-entry word/byte flag tables. Evaluation per
  span:
  1. normalise printable ASCII (letters/digits/selected symbols fold to
     uppercase, unsupported bytes become spaces);
  2. look up the exception dictionary bucket for the first letter; a match
     emits its replacement and sets the match score;
  3. otherwise apply contextual rules from the bucket for the current letter:
     left/right condition strings (literal characters and the symbol set
     ` `, `#`, `%`, `&`, `+`, `.`, `:`, `<`, `>`, `?`, `@`, `^`, `b`) are
     compared against the current input and already emitted replacement
     context, the best-scoring rule rewrites the input, and replacements
     marked with a trailing backtick increment the score;
  4. when no rule changed progress, insert the default stress marker at the
     first matching stressed-vowel pair if the word is not already stressed;
  5. convert phoneme letters to Cyrillic through the conversion table, turning
     stress digits 3-9 into `+` before the corresponding vowel.
- Spans are maximal runs of ASCII alphanumerics, apostrophe, hyphen, slash,
  ampersand, plus, space and tab; leading/trailing whitespace and edge
  separators are preserved, and only spans containing an ASCII letter are
  translated. Cyrillic text, clause punctuation and pure digits pass through
  unchanged. Translated spaces are collapsed and trimmed. Examples: `Linux` ->
  `ли+накс`, `music` -> `мю+узик`, `u` -> `ю+у`, `The quick brown fox` ->
  `за куи+к бра+ун фо+кс`, `Hello world` -> `хэ+лоу во+рлд`, `unknownword`
  -> `анно+унворд`, `blorptastic` -> `бло+рптэстик`, `qwerty` -> `кво+рти`,
  `xyzzy` -> `зи+зи`, `IBM` -> `а+й би э+м`, `x-ray` -> `э+кс рэ+й`,
  `don't` -> `до+унт`, `2nd` -> `сэ+кэнд`, `Привет hello мир` ->
  `Привет хэ+лоу мир`.
- **Built-in frontend**: when the table is present, lowercased input is
  translated by the same span pipeline before tokenisation/G2P; the ALLOPHON
  path uses the translation for its pre-stress text. Without the table
  (synthetic pack and older 1.0.0/1.0.1 packs), both paths retain the shared
  clean-room word table (`hello`→`хэ+лоу`, `world`→`во+рлд`, `test`→`тэ+ст`,
  `speech`→`спи+ч`, `linux`→`ли+накс`, `music`→`мю+узик`) and a deterministic
  letter/digraph fallback (`sh`→ш, `ch`→ч, `ph`→ф, `th`→т, `ck`→к, `qu`→кв,
  double vowels collapsed, word-final `o`→оу, `x`→кс, `y` initial→й else и,
  `j`→дж; `g` before `e/i/y`→дж, `c` before `e/i/y`→с else к; `a` is `а`
  word-finally and `э` otherwise). The first vowel of a transliterated word is
  stressed unless an explicit mark is present. Single letters use letter
  names/pronunciations (`a`→`а`, `b`→`би+`, `u`→`ю+у`); `a+b` switches to
  space-joined letter names.
- Clean-room evaluation details: rule scans are bounded by the bucket blob
  (no reads past the table), a bucket start is treated as a left terminator,
  and the phoneme conversion buffer grows with the input. This makes
  boundary inputs such as the bucket-leading ordinal rule (`1st` ->
  `фё+рст`) and single-digit words deterministic without depending on
  uninitialised memory. Mixed Russian/Latin input is
  accepted and deterministic.
- Input is UTF-8 in the Rust/C/CLI APIs. The ALLOPHON frontend converts to
  its internal single-byte encoding; uppercase Cyrillic is lowercased during
  preprocessing. Output is mono S16LE at the pack sample rate (22050 Hz for
  the reference pack).

## API and CLI mapping

| Control | Rust / CLI | C ABI | Notes |
|---|---|---|---|
| Voice | `voice` / `--voice` | `voice` | id, display name or alias; default from pack (`diktor`) |
| Dictionary | `user_stress` / `--dict` | `dict_path` | file or directory |
| Timbre | `timbre` / `--timbre` | `timbre` | -1 default, else 0..9 |
| Speed | `speed` / `--speed` | `speed` | -1 default, else 0..9 |
| Rate | `rate` / `--rate` | `rate` | 0.0 = discrete speed; >0 continuous multiplier clamped [0.25, 4.0], overrides speed |
| Pitch / tuning | `pitch` or `tuning` / `--pitch`, `--tuning` | `pitch` | `pitch` 0..100 maps to tuning = pitch*20; `tuning` 1000 neutral (CLI `--tuning`); C ABI uses `pitch` |
| Volume | `volume` / `--volume` | `volume` | Rust/CLI factor 0.0..1.0 (default 0.8); C ABI percent 0..100 (-1 = 80) |
| Engine | `engine` / `--engine` | `engine` | `auto`, `allophon`, `builtin` |
| Chunk | `chunk_samples` / `--chunk`, `--chunk-ms` | `chunk_samples` | default 1102 (50 ms), clamped [64, 65536] in the C ABI |

Text command blocks override these values after they are parsed. A `{ ... }`
voice block resets timbre, speed, rate, class bits, detune pair and engine
path to the preset's values.
