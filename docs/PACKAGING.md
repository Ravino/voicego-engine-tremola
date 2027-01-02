# Packaging, release notes and main-repository integration

This repository publishes two kinds of assets:

1. **engine release bundles** on tags `v<version>` (from `VERSION`):
   `tremola-tts-0.1.2-linux-{amd64,arm64}.tar.gz`;
2. **voice pack data** on the `voicepacks-v1` release:
   `tremola-voice-full-1.0.2.tar.gz` and its sidecars/manifests.

The release workflow publishes engine bundles on a tag push; the voice pack is
uploaded to `voicepacks-v1` as a data-only release. Voice data is never
committed to git.

## Engine release bundles

Prerequisites: Rust toolchain (or set `TREMOLA_RUST_TOOLCHAIN` to a rustup root
containing `cargo/` and `rustup/`), `cc`, `python3`, `tar`, `gzip`,
`sha256sum`.

```sh
cargo build --release --locked
./scripts/build_ffi.sh --locked          # stages dist/{lib,include,bin}
VERSION="$(tr -d '[:space:]' < VERSION)"
./scripts/package_release.sh "$VERSION" linux-amd64 "v$VERSION" release-assets
# or: ./scripts/package_release.sh linux-amd64 "v$VERSION" release-assets
```

`package_release.sh` accepts `VERSION PLATFORM [TAG] [OUTDIR]` or
`PLATFORM [TAG] [OUTDIR]` (version from `VERSION`), refuses a version that
differs from the `VERSION` file, and requires the staged `dist/` artifacts.

Archive layout (directly at the archive root, deterministic GNU tar.gz with
sorted members, mtime 0, uid/gid 0 and `gzip -n -9`):

```text
libtremola_tts.a
libtremola_tts.so
tremola-tts
include/tremola_tts.h
README.md
CHANGELOG.md
LICENSE
LICENSE-MIT
LICENSE-APACHE
VERSION
SHA256SUMS
docs/*.md
configs/tremola-plugin.json
tools/*.py
scripts/gate.sh
scripts/ffi_c_test.sh
scripts/package_voicepack.sh
scripts/make_synthetic_pack.py
tests/c/abi_smoke.c
tests/vectors/*.tsv
```

Sidecars written next to the archive:

- `tremola-tts-0.1.2-linux-<arch>.tar.gz.sha256` — `sha256sum` sidecar;
- `tremola-tts-0.1.2-linux-<arch>.manifest.json` — schema 1 JSON with
  `name:"tremola-tts"`, `version:"0.1.2"`, `tag`, `platform`, `archive`,
  `archive_sha256`, `rustc` and the sorted `files` map of member paths to
  SHA-256 digests.

`package_release.sh` is deterministic: building twice from the same staged
files produces byte-identical archives (checked in CI and in `scripts/gate.sh`).
`libtremola_tts.so` has only libc/libgcc/vdso/ld runtime dependencies and
exports only `tremola_tts_*` symbols (checked by `scripts/gate.sh`). The
engine tarball never contains voice packs, extracted data, reference captures
or research tooling.

The release workflow (`.github/workflows/release.yml`) triggers on
`v[0-9]*` tags, checks that the tag equals `v$(cat VERSION)`, builds amd64 on
`ubuntu-24.04` and arm64 on `ubuntu-24.04-arm`, runs the test/FFI/linkage
checks, packages one bundle per architecture, and uploads both archives with
their `.sha256` and `.manifest.json` sidecars to the GitHub Release. It does
not trigger for `voicepacks-v1` (which does not start with `v` followed by a
digit).

## Voice pack archive (`voicepacks-v1`)

The pack directory is built locally from the private voice data (the
converter is a local-only tool and is not published). A public pack directory
contains:

```text
pack/
  meta.tsv                 key<TAB>value identity metadata
  pack.json                format "voicego.tremola.voicepack", version 1
  manifest.json            format "tremola-pack/1" with 642 unit entries
  engine.json              format "tremola-engine/1" with ALLOPHON/builtin
                           tables, presets, phone groups
  frontend_tables.json     frontend/seg5/seg6/seg8 rule tables
  voice.pcm                1,767,562 bytes of S16LE PCM unit blocks
  builtin_banks.bin        40,318 bytes of waveform-bank sample data
  dicts/
    en_front.bin           246,229-byte binary English frontend table
    ru_stress_base.tsv     402 entries
    ru_stress_dict.tsv     153,550 entries
    ru_stress_extra.tsv    179 entries
    ru_stress_c3.tsv       4,108 entries
    ru_rules_blocks.tsv    480 entries
    owndict_yo.tsv         2,338 entries
    owndict_stress.tsv     5,256 entries
```

Package and validate:

```sh
./scripts/package_voicepack.sh /path/to/pack/full release-assets
# equivalent to:
python3 -I tools/package_voice_pack.py --pack /path/to/pack/full \
    --outdir release-assets --id full --version 1.0.2 --tag voicepacks-v1
```

Outputs in `release-assets/`:

- `tremola-voice-full-1.0.2.tar.gz` — deterministic USTAR tar.gz whose root
  members are the 15 files above (no wrapper directory), sorted by path,
  mode 0644, uid/gid 0, mtime 0, gzip mtime 0;
- `tremola-voice-full-1.0.2.tar.gz.sha256` — `sha256sum` sidecar;
- `tremola-voice-full-1.0.2.manifest.json` — schema 1 per-pack manifest:
  `schema_version:1`, `name`/`asset_id:"tremola-voice-full"`,
  `engine:"tremola"`, `id:"full"`, `asset_version:"1.0.2"`,
  `archive:"tremola-voice-full-1.0.2.tar.gz"`, `sha256`, `size:1423419`,
  `format:"tar.gz"`, `install_path:"full"`, `bytes:6044373`,
  `files` (all 15 members with size and SHA-256), `pack` (name, display
  name, engine, language `ru`, sample rate 22050, channels 1, 10 voice ids,
  unit counts, PCM size/hash, dictionary presence incl. `has_en_front:true`), `license:"Unknown
  (Tremola voice pack data; see release notes)"`, `license_class:"unknown"`,
  `license_url`, `source_url`, `source_revision:"voicepacks-v1"` and
  `build_recipe:"tremola-voice-pack-release-v1"`;
- `voicepacks-manifest.json` — combined release manifest with
  `schema_version:1`, `name:"tremola-voicepacks"`, `engine:"tremola"`,
  `tag:"voicepacks-v1"`, `asset_version:"1.0.2"`, source/licence/build-recipe
  fields and one asset entry (`id:"full"`, `asset_id:"tremola-voice-full"`,
  `install_path:"full"`, `sample_rate:22050`, `sha256`, `size`,
  `manifest`, `sidecar`, the 10 voice ids);
- `SHA256SUMS` — sorted checksums of the archive, sidecar and both manifests.

The 1.0.2 pack updates `meta.tsv` to `version 1.0.2` and adds
`dicts/en_front.bin` (the 246,229-byte binary English exception
dictionary/ruleset table) registered under the `en_front` dictionary key in
`pack.json` and `manifest.json`; the pack manifest summary reports
`has_en_front:true`. `voice.pcm`, `builtin_banks.bin`, `engine.json`,
`frontend_tables.json`, the voice list and all seven TSV dictionaries are
unchanged from 1.0.1 (the 1.0.1 `upper_alphabet` and stress metadata updates
remain in place).

Measured full pack (release data asset only, not in git):

- **archive size 1,423,419 bytes**, SHA-256
  `f7ac3411d22748f6a1ac47e3068769dd421327149bbdc2941eedb314a9bd69d3`;
- unpacked payload 6,044,373 bytes over 15 files;
- `voice.pcm` 1,767,562 bytes, SHA-256
  `2a3e11b7d2400aa61cef1d748b76fbf39e3cd10f124528de85fcc9aa3f8277fa`;
  642 units (566 with pitch marks), 10 voices, 10x6 preset table;
- deterministic: two packaging runs produce byte-identical archives.

The packaging tool validates `meta.tsv` (`name`, `engine=tremola`, `language`,
`sample_rate`, `channels`, `sample_format`, `version`, `voices`),
`pack.json` (10 exact voice ids, preset table 10x6, file and dictionary
maps), `manifest.json` (unit count, PCM offsets/sizes within `voice.pcm`,
dictionary table), scans metadata for foreign names and private redistribution
wording, rejects symlinks and unexpected files, and writes deterministic
archives.

To publish, the `voicepacks-v1` GitHub Release on
`Ravino/voicego-engine-tremola` is reused: upload only the three versioned
1.0.2 assets (`tremola-voice-full-1.0.2.tar.gz`,
`tremola-voice-full-1.0.2.tar.gz.sha256` and
`tremola-voice-full-1.0.2.manifest.json`); the existing 1.0.0/1.0.1 assets
and the shared 1.0.0 `voicepacks-manifest.json`/`SHA256SUMS` remain unchanged.

## Main-repository integration requirements

The main `voicego` repository was not modified. Read-only inspection of
`scripts/plugin_catalog_metadata.py`, `scripts/plugin_catalog_common.py`,
`scripts/plugin_upstreams.py`, `scripts/build_plugin_catalog.py`,
`scripts/build_kadet_voice_assets.py`, `scripts/build_plugin_rust_arm64.sh`,
`plugins/upstreams.lock.json` and `.github/workflows/plugin-catalog-publish.yml`
shows the following changes are needed to integrate `tremola` like
`zarya`/`kadet`/`largo`:

1. **Engine catalog entry** in `scripts/plugin_catalog_metadata.py`:
   - add `"tremola"` to `ENGINE_ORDER` (at the end after `"largo"` or the
     desired catalog order);
   - add an `ENGINE_META["tremola"]` entry: `display_name:"Tremola"`,
     clean-room description referencing `Ravino/voicego-engine-tremola` and
     its `voicepacks-v1` data asset, `tags:["tremola","ru"]`,
     `catalog_tags:["tremola","ru"]`, `group:"main"`,
     `source_repo:"https://github.com/Ravino/voicego-engine-tremola"`;
   - add `ENGINE_MIN_VOICEGO["tremola"] = CATALOG_REFRESH_MIN_VOICEGO`,
     `ENGINE_PROTOCOL_MIN_MINOR["tremola"] = 0`,
     `ENGINE_VERSION_PROVENANCE["tremola"] = {license:"MIT OR Apache-2.0",
     license_url:"https://github.com/Ravino/voicego-engine-tremola/blob/v0.1.2/LICENSE",
     license_class:"free",
     source_url:"https://github.com/Ravino/voicego-engine-tremola/releases/tag/v0.1.2",
     source_revision:"<commit sha of tag v0.1.2>",
     build_recipe:"tremola-engine-release-v1"}`;
   - add `CONFIG_SCHEMA_FIELDS["tremola"]` descriptors: `data_path` (default
     `""`; `<data_path>/full/` holds the pack, default
     `$XDG_DATA_HOME/voicego/engines/tremola/data`), optional `voices_dir`,
     optional `dict_path` (alias `dict_dir`, passed as `params.dict_path`),
     `default_voice` (default `"diktor"`), `early_stream` (bool, default
     true), `chunk_samples` (default 1024, min 64, max 65536), `speed`
     (0..100, default 50), `pitch` (0..100, default 50), `volume` (0..100,
     default 100), optional `rate`/`pitch_scale`/`volume_scale`, `engine`
     enum `auto|allophon|builtin`, `dict_on`, `lang` (`ru`), `timbre`
     (0..9, optional), `tuning` (0..2000, default 1000);
   - add `VOICES_META["tremola"] = {"mode": "dynamic"}`;
   - add `REQUIREMENT_SPECS["tremola"]` with one entry:
     `{id:"tremola_voices", kind:"voice_data", config_key:"data_path",
     default:"", provided_by:["catalog","user"], optional:false}`.
2. **Voice pack catalog entry**:
   - add constants: `TREMOLA_VOICE_SOURCE_URL` =
     `https://github.com/Ravino/voicego-engine-tremola/releases/tag/voicepacks-v1`,
     `TREMOLA_VOICE_SOURCE_REVISION = "voicepacks-v1"`,
     `TREMOLA_VOICE_DATA_BUILD_RECIPE = "tremola-voice-pack-release-v1"`,
     `TREMOLA_VOICE_ASSET_VERSION = "1.0.2"`,
     `TREMOLA_VOICE_LOCK_ENTRY = "tremola-voice-packs"`,
     `TREMOLA_VOICE_REQUIREMENT_ID = "tremola_voices"`,
     `TREMOLA_VOICE_PACKS = [("full", "Tremola Russian Character Voices",
     22050)]`, and
     `TREMOLA_VOICE_LICENSE = {license:"Unknown (Tremola voice pack data; see
     release notes)", license_class:"unknown", license_url:
     TREMOLA_VOICE_SOURCE_URL}`;
   - add `_tremola_voice_asset_templates()` using `_data_asset_common` with
     `asset_id:"tremola-voice-full"`, `kind:"voice"`, `requires_plugin:
     ">=1.0.0 <2.0.0"`, `install_path:"full"`, `recommended:true`,
     `language:"ru"`, `voice:"full"`, tags
     `["data","voice","tremola","ru","full"]`, `display_name` and
     description mentioning the 10 character voices (or dynamic voice list),
     `source_url`/`source_revision`/`build_recipe`/`license_info` above and
     `min_voicego=ENGINE_MIN_VOICEGO["tremola"]`;
   - register `TREMOLA_ASSET_TEMPLATES` in `PLUGIN_ASSETS["tremola"]` and in
     `build_plugin_catalog.py` data-asset maps (runtime assets, except when
     catalog-only);
   - add `ASSET_KINDS["tremola"]`:
     `{contract_version:1, kinds:{voice:{class:"data", display:{singular:
     "voice pack", plural:"voice packs"}, binding:{requirement:
     "tremola_voices", runtime_key:"data_path", root:"engine_data",
     path_policy:"component"}, layout:{validator:"generic_tree",
     required:["meta.tsv","pack.json","manifest.json","engine.json",
     "frontend_tables.json","voice.pcm","builtin_banks.bin","dicts/*.tsv",
     "dicts/en_front.bin"],
     forbidden:["*.tar*","*.so*","lib/"]}}}}`.
     (The loader treats `frontend_tables.json`, `builtin_banks.bin`,
     `dicts/` and `dicts/en_front.bin` as optional in the format, but the
     catalog asset is the full pack and all 15 files are expected.)
3. **Lock entries** in `plugins/upstreams.lock.json` (schema 1):
   - `tremola-engine`: `kind:"engine"`, `artifact_source:"upstream"`,
     `asset_watch:"all"`, `build_recipe_id:"tremola-engine-release-v1"`,
     `commit:"<tag v0.1.2 commit sha>"`, `ref:"v0.1.2"`,
     `repo:"Ravino/voicego-engine-tremola"`,
     `source_url:"https://github.com/Ravino/voicego-engine-tremola/releases/tag/v0.1.2"`,
     `release_tag_pattern:"^v[0-9]+\\.[0-9]+\\.[0-9]+(?:[-+][A-Za-z0-9.-]+)?$"`,
     `track_latest:true`, `watched:"releases"`,
     `license:"MIT OR Apache-2.0 (engine code and synthetic pack; voice packs
     licensed separately)"`, `notes` describing staticlib-only plugin staging
     (never `libtremola_tts.so`), `engine:{c_abi:{major:1,minor:0}, name:
     "tremola", version:"0.1.2", min_glibc:"2.31",
     supported_arches:["amd64","arm64"], header_sha256:"<sha of
     include/tremola_tts.h>"}`, and `expected_artifacts` for
     `tremola-tts-0.1.2-linux-amd64.tar.gz` (id `tremola-engine-amd64`) and
     `tremola-tts-0.1.2-linux-arm64.tar.gz` (id `tremola-engine-arm64`) with
     `archive`, `url` under `releases/download/v0.1.2/`, pinned `size` and
     `sha256` from the release sidecars;
   - `tremola-voice-packs`: `kind:"data"`, `artifact_source:"upstream"`,
     `asset_watch:"pinned-only"`,
     `build_recipe_id:"tremola-voice-pack-release-v1"`,
     `ref:"voicepacks-v1"`, `repo:"Ravino/voicego-engine-tremola"`,
     `source_url:"https://github.com/Ravino/voicego-engine-tremola/releases/tag/voicepacks-v1"`,
     `release_tag_pattern:"^voicepacks-v[0-9]+$"`, `track_latest:true`,
     `watched:"releases"`, `license:"Unknown (Tremola voice pack data; see
     release notes)"`, `notes` describing the full 10-voice pack,
     `expected_artifacts:[{id:"tremola-voice-full",
     archive:"tremola-voice-full-1.0.2.tar.gz", size:1423419,
     sha256:"f7ac3411d22748f6a1ac47e3068769dd421327149bbdc2941eedb314a9bd69d3",
     url:"https://github.com/Ravino/voicego-engine-tremola/releases/download/voicepacks-v1/tremola-voice-full-1.0.2.tar.gz"}]`.
4. **Go plugin binary** `cmd/voicego-engine-tremola` (separate plugin, like
   `cmd/voicego-engine-kadet`):
   - cgo-link `libtremola_tts.a` statically and include `include/tremola_tts.h`;
     the resolver/build recipe stages only `include/tremola_tts.h`,
     `libtremola_tts.a`, `configs/`, docs and licences from the bundle —
     never `libtremola_tts.so` or the CLI — preserving the `make verify-ldd`
     invariant that `voicegod` links no native TTS library;
   - voice discovery reads `<data_path>/full/pack.json` (`voices[].id`,
     `name`, `engine`, `timbre`, `speed`, `default`, `aliases`) and reports
     the 10 voices at 22050 Hz mono S16LE; default voice `diktor`;
   - call `tremola_tts_engine_new`, `tremola_tts_stream_new` and
     `tremola_tts_stream_synthesize` with a chunk callback forwarding PCM;
     support cancel via `tremola_tts_stream_cancel` from a goroutine on cancel
     requests; reuse an engine handle per data path (pack load ~36 ms);
   - plugin defaults: `early_stream:true`, `chunk_samples:1024`, speed 50
     (map host rate factor to `params.rate` or `speed`; mapping table below),
     pitch 50, volume 100, dictionary path/dir via `params.dict_path`,
     engine override via `params.engine` (`auto`/`allophon`/`builtin`);
   - mapping: native `speed` is 0..9 (host `speed` 0..100 maps to
     `round(speed/100*9)` or use `params.rate = max(0.3, speed/50)` and let
     the engine clamp to [0.25, 4.0]); host pitch 0..100 maps directly to
     `params.pitch`; host volume 0..100 maps directly to `params.volume`
     (`0` mutes); timbre 0..9 optional; tuning default 1000;
   - add engine build recipe `tremola-engine-release-v1` (bundle layout
     above) to the recipe registry / `scripts/build_plugin_rust_arm64.sh` and
     the catalog workflow engine lists, artifact checks, data-asset build step
     and manifest validation analogous to `kadet`.
5. **Data asset builder and catalog workflow**:
   - add `scripts/build_tremola_voice_assets.py` analogous to
     `scripts/build_kadet_voice_assets.py`, but handling the multi-file
     Tremola pack (`PACK_FILES` = the 15 members, including
     `dicts/en_front.bin`; validate `meta.tsv`, `pack.json`, `manifest.json`
     and `files` digests from the per-pack manifest; repack deterministically
     and compare bytes);
   - add `tremola` to the engine loops, build matrix (amd64/arm64), data
     asset steps, manifest/asset-id checks and data-manifest arguments in
     `.github/workflows/plugin-catalog-publish.yml`, and to the smoke script
     (`check_asset_installed tremola tremola-voice-full`).
6. **Smoke/tests**: add catalog tests mirroring `test_kadet_voice_assets.py`
   and `test_plugin_upstreams.py` assertions (lock entry fields, archive
   size/hash, 15 files incl. `dicts/en_front.bin`, 10 voice ids), plus a
   plugin config test using
   `configs/tremola-plugin.json`.

### Integration update for engine 0.1.2 / voice pack 1.0.2

No plugin source or C ABI changes are needed (ABI v1 is unchanged), but the
main repository pins and catalog metadata must move to the new versions:

- **Engine pin**: `ENGINE_VERSION_PROVENANCE["tremola"]` source URL/tag
  `v0.1.2`, `source_revision` = tag `v0.1.2` commit, license URL tag
  `v0.1.2`; lock entry `tremola-engine` `ref:"v0.1.2"`,
  `source_url:.../releases/tag/v0.1.2`, `engine.version:"0.1.2"`,
  `commit` = tag commit, `expected_artifacts` updated to
  `tremola-tts-0.1.2-linux-{amd64,arm64}.tar.gz` with the new release
  SHA-256/size and `url` under `releases/download/v0.1.2/`; plugin
  `cmd/voicego-engine-tremola` version bump to `1.0.2` with the same C ABI
  staticlib staging and `tremola` plugin manifest version.
- **Data asset pin**: `TREMOLA_VOICE_ASSET_VERSION = "1.0.2"`; lock entry
  `tremola-voice-packs` `expected_artifacts` updated to
  `archive:"tremola-voice-full-1.0.2.tar.gz"`, `size:1423419`,
  `sha256:"f7ac3411d22748f6a1ac47e3068769dd421327149bbdc2941eedb314a9bd69d3"`,
  `url:.../releases/download/voicepacks-v1/tremola-voice-full-1.0.2.tar.gz`;
  catalog data manifest/`tremola-voice-data-manifest.json` regenerated from
  the new release. Update `PACK_FILES` (15 members, adding
  `dicts/en_front.bin`), the `ASSET_KINDS["tremola"]` required layout
  (add `dicts/en_front.bin`) and any tests asserting pack size/file count or
  manifest `bytes`/`files`.
- **Pack metadata changes consumers should expect**: `meta.tsv version` is
  `1.0.2`; `pack.json` and `manifest.json` `dictionaries` add
  `"en_front":"dicts/en_front.bin"`; `dicts/en_front.bin` is 246,229 bytes
  (magic `TREMENF1`); the per-pack manifest `pack` summary adds
  `has_en_front:true`; `voice.pcm` is unchanged at 1,767,562 bytes with
  SHA-256 `2a3e11b7d2400aa61cef1d748b76fbf39e3cd10f124528de85fcc9aa3f8277fa`;
  all other 14 pack files are byte-identical to 1.0.1. Engine 0.1.2 supports
  packs without `en_front` (synthetic, 1.0.0, 1.0.1) by falling back to the
  shared word table/letter path.
- The 1.0.0 and 1.0.1 voice pack assets remain published and immutable;
  consumers pinned to those versions continue to resolve the old archives by
  URL/SHA-256. Only the three versioned 1.0.2 assets are added to
  `voicepacks-v1`; the shared 1.0.0 `voicepacks-manifest.json` and
  `SHA256SUMS` are not modified.

## Local verification record (0.1.2, 2027-01-02)

- Toolchain: project-local rustc/cargo 1.101.0
  (`stable-x86_64-unknown-linux-gnu`), gcc 14.2, Python 3.13.
- `scripts/gate.sh` with
  `TREMOLA_TEST_PACK=/www/voicego/tmp/tremola-pack-build/full-1.0.2`:
  fmt, clippy, release build, synthetic pack, all tests (33 tests), clean
  scan, C ABI smoke on synthetic + full pack, `tools/gate.py` (60 checks) on
  both packs, `ldd`/`nm` linkage and symbol checks, deterministic engine
  bundle dry run and deterministic voice pack dry run — all passed
  (`gate OK`).
- Additional parity checks: English ruleset differential 1,557/1,557 entries
  against the clean-room rule prototype (1,555/1,557 versus the reference
  executable with 2 intentional bounded-scan fixes); 101/101 public-layer
  audio probes byte-identical to the clean-room prototype (prototype vs local
  reference captures: 97 exact, 4 output-stage artifacts, 0 mismatches);
  English and pre-stressed Cyrillic audio equality on ALLOPHON and built-in
  paths; golden vectors regenerated and checked (41 real + 41 synthetic).
- Deterministic engine bundle dry run: two builds byte-identical;
  `tremola-tts-0.1.2-linux-amd64.tar.gz` generated with `.sha256` and
  `.manifest.json`; `ldd` shows only libc/libgcc/vdso/ld, exported symbols
  are only `tremola_tts_*`.
- Deterministic voice pack: two runs byte-identical;
  `tremola-voice-full-1.0.2.tar.gz` 1,423,419 bytes, SHA-256
  `f7ac3411d22748f6a1ac47e3068769dd421327149bbdc2941eedb314a9bd69d3`;
  15 root members; `.sha256`, `.manifest.json`, `voicepacks-manifest.json`
  and `SHA256SUMS` verified.
- Clean scan (`scripts/check_clean.py`): no legacy names or private
  redistribution wording in tracked content or pack metadata.
- arm64 was not built locally; the release workflow matrix handles it.

## Published release record

- Repository: `https://github.com/Ravino/voicego-engine-tremola`
- Engine release tag: `v0.1.2` — `tremola-tts-0.1.2-linux-{amd64,arm64}.tar.gz`
  with `.sha256` and `.manifest.json` sidecars; SHA-256 values recorded in
  the release notes and the main-repository lock entry.
- Voice pack release: `voicepacks-v1` — `tremola-voice-full-1.0.2.tar.gz`
  SHA-256 `f7ac3411d22748f6a1ac47e3068769dd421327149bbdc2941eedb314a9bd69d3`
  (size 1,423,419 bytes), plus sidecar
  `tremola-voice-full-1.0.2.manifest.json` and
  `tremola-voice-full-1.0.2.tar.gz.sha256`; the immutable 1.0.0 and 1.0.1
  assets remain alongside them.
