/* Tremola TTS engine — stable C ABI v1.
 *
 * Strings returned through out-pointers (char **) are owned by the caller and
 * released with tremola_tts_string_free(). Strings returned as const char *
 * are borrowed and remain valid while the owning engine handle is alive.
 * Audio callbacks receive borrowed signed 16-bit mono PCM at the pack sample
 * rate (22050 Hz for the reference pack) valid only during the callback;
 * return non-zero to continue or zero to cancel after that chunk. The stream
 * handle supports concurrent cancellation from another thread via
 * tremola_tts_stream_cancel() while tremola_tts_stream_synthesize() runs.
 */
#ifndef TREMOLA_TTS_H
#define TREMOLA_TTS_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define TREMOLA_TTS_ABI_VERSION 1u

/* Minimum accepted tremola_tts_params.struct_size (fields through volume).
 * Older/smaller prefixes receive defaults for fields they do not carry;
 * larger structs built against future headers are read using this v1 prefix. */
#define TREMOLA_TTS_PARAMS_MIN_SIZE 44u

enum {
    TREMOLA_TTS_OK = 0,
    TREMOLA_TTS_ERR_INVALID = -1,
    TREMOLA_TTS_ERR_IO = -2,
    TREMOLA_TTS_ERR_SYNTH = -3,
    TREMOLA_TTS_ERR_CANCELLED = -4,
    TREMOLA_TTS_ERR_BUSY = -5,
    TREMOLA_TTS_ERR_PANIC = -6
};

typedef struct tremola_tts_engine tremola_tts_engine;
typedef struct tremola_tts_stream tremola_tts_stream;

/* PCM callback: mono int16 samples at sample_rate; return 0 to cancel. */
typedef int (*tremola_tts_pcm_callback)(
    const int16_t *samples,
    size_t sample_count,
    uint32_t sample_rate,
    void *userdata);

/* Initialize with tremola_tts_params_init() (1024-sample chunks) or
 * tremola_tts_params_init_low_latency() (256-sample chunks) before passing
 * to stream_new()/synthesize(). A NULL params pointer selects defaults.
 *
 * Negative values select voice/default behavior:
 *   voice       NULL/"" -> pack default voice (diktor)
 *   dict_path   NULL/"" -> no user dictionary; else file or directory
 *   timbre      -1 preset default, else 0..9
 *   speed       -1 preset default, else 0..9
 *   rate        0.0 uses the speed grid; >0 continuous multiplier (1.0
 *               normal, 2.0 twice as fast), clamped [0.25, 4.0]
 *   pitch       -1 tuning 1000; else 0..100 maps to tuning = pitch * 20
 *   volume      -1 default 80; else 0..100 percent (0 mutes)
 *   engine      NULL/""/"auto" voice preset path; "allophon" forces the
 *               ALLOPHON PSOLA path (useful for diktor and other voices);
 *               "builtin" forces the waveform-bank path
 *   chunk_samples 0 default 1024; clamped [64, 65536]
 *   flags, reserved must be zero.
 *
 * Text supports { Voice }, { Тембр N }, { Скорость N } and related command
 * blocks; commands in text are applied after the parameter defaults. */
typedef struct tremola_tts_params {
    uint32_t struct_size;    /* sizeof(tremola_tts_params), or prefix size >= 44 */
    const char *voice;       /* voice id (diktor, petrovich, ...), name or alias */
    const char *dict_path;   /* optional user stress dictionary file/directory */
    int32_t timbre;          /* 0..9; -1 = voice preset default */
    int32_t speed;           /* 0..9; -1 = voice preset default */
    float rate;              /* 0.0 = speed grid; else continuous multiplier */
    int32_t pitch;           /* 0..100; -1 = tuning 1000 */
    int32_t volume;          /* 0..100 percent; -1 = 80 */
    const char *engine;      /* "auto" (default), "allophon" or "builtin" */
    uint32_t chunk_samples;  /* callback chunk size; 0 = 1024 */
    uint32_t flags;          /* must be zero */
    uint32_t reserved[4];    /* must be zero */
} tremola_tts_params;

uint32_t tremola_tts_abi_version(void);
const char *tremola_tts_version(void);
/* Last error message on the calling thread (valid until the next FFI call). */
const char *tremola_tts_last_error(void);

void tremola_tts_params_init(tremola_tts_params *params);
void tremola_tts_params_init_low_latency(tremola_tts_params *params);

/* Open a pack directory, or pass NULL/"" to search TREMOLA_PACK_DIR,
 * TREMOLA_PACKS_DIR and standard per-user voice pack locations. */
int tremola_tts_engine_new(const char *pack_dir, tremola_tts_engine **out_engine);
void tremola_tts_engine_free(tremola_tts_engine *engine);
const char *tremola_tts_engine_pack_id(const tremola_tts_engine *engine);
const char *tremola_tts_engine_pack_name(const tremola_tts_engine *engine);
const char *tremola_tts_engine_pack_version(const tremola_tts_engine *engine);
uint32_t tremola_tts_engine_sample_rate(const tremola_tts_engine *engine);
uint32_t tremola_tts_engine_voice_count(const tremola_tts_engine *engine);

/* Return a JSON array of the pack voices. Release *out_json with
 * tremola_tts_string_free(). */
int tremola_tts_list_voices(const char *pack_dir, char **out_json);
void tremola_tts_string_free(char *s);

int tremola_tts_stream_new(const tremola_tts_engine *engine,
                           const tremola_tts_params *params,
                           tremola_tts_stream **out_stream);
void tremola_tts_stream_free(tremola_tts_stream *stream);
/* Clause-incremental streaming: emits PCM chunks as each clause is rendered.
 * Returns TREMOLA_TTS_ERR_CANCELLED when the callback returns 0 or
 * tremola_tts_stream_cancel() was called; emitted chunks are then an exact
 * prefix of the full render. */
int tremola_tts_stream_synthesize(tremola_tts_stream *stream,
                                  const char *text_utf8,
                                  tremola_tts_pcm_callback callback,
                                  void *userdata);
void tremola_tts_stream_cancel(tremola_tts_stream *stream);

/* One-shot convenience wrapper: create stream, synthesize, free stream. */
int tremola_tts_synthesize(const tremola_tts_engine *engine,
                           const char *text_utf8,
                           const tremola_tts_params *params,
                           tremola_tts_pcm_callback callback,
                           void *userdata);

#ifdef __cplusplus
}
#endif

#endif /* TREMOLA_TTS_H */
