#define _POSIX_C_SOURCE 200809L
#include <pthread.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include "tremola_tts.h"

typedef struct {
    uint64_t chunks;
    uint64_t samples;
    uint64_t hash;
    int stop_after;
    size_t expect_chunk;
    double first_callback_ms;
    double t0_ms;
    int16_t *buf;
    size_t len;
    size_t cap;
    void *stream;
    int busy_rc;
    int nested_tried;
    pthread_mutex_t *mu;
    pthread_cond_t *cv;
    int *first_seen;
    int *cancel_done;
} State;

static double now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec * 1000.0 + (double)ts.tv_nsec / 1e6;
}

static void state_init(State *s) {
    memset(s, 0, sizeof(*s));
    s->hash = 14695981039346656037ull;
    s->first_callback_ms = -1.0;
    s->busy_rc = 12345;
}

static void state_free(State *s) {
    free(s->buf);
    s->buf = NULL;
}

static uint64_t fnv_bytes(uint64_t h, const void *data, size_t n) {
    const uint8_t *p = (const uint8_t *)data;
    for (size_t i = 0; i < n; i++) {
        h ^= (uint64_t)p[i];
        h *= 1099511628211ull;
    }
    return h;
}

static int on_pcm(const int16_t *samples, size_t n, uint32_t sr, void *ud) {
    State *s = (State *)ud;
    if (!samples || sr != 22050) return 0;
    if (s->first_callback_ms < 0.0 && s->t0_ms > 0.0) {
        s->first_callback_ms = now_ms() - s->t0_ms;
    }
    s->chunks++;
    s->samples += n;
    if (s->len + n > s->cap) {
        size_t nc = s->cap ? s->cap * 2 : 65536;
        while (nc < s->len + n) nc *= 2;
        int16_t *nb = (int16_t *)realloc(s->buf, nc * sizeof(int16_t));
        if (!nb) return 0;
        s->buf = nb;
        s->cap = nc;
    }
    memcpy(s->buf + s->len, samples, n * sizeof(int16_t));
    s->len += n;
    s->hash = fnv_bytes(s->hash, samples, n * sizeof(int16_t));
    if (s->stream && !s->nested_tried) {
        s->nested_tried = 1;
        s->busy_rc = tremola_tts_stream_synthesize(
            (tremola_tts_stream *)s->stream, "Привет", on_pcm, s);
    }
    if (s->mu && s->first_seen && s->cancel_done && s->chunks == 1) {
        pthread_mutex_lock(s->mu);
        *s->first_seen = 1;
        pthread_cond_signal(s->cv);
        while (!*s->cancel_done) pthread_cond_wait(s->cv, s->mu);
        pthread_mutex_unlock(s->mu);
    }
    if (s->stop_after > 0 && (int)s->chunks >= s->stop_after) return 0;
    return 1;
}

static int check(int cond, const char *what) {
    if (!cond) {
        fprintf(stderr, "abi_smoke FAILED: %s\n", what);
        return 1;
    }
    return 0;
}

typedef struct {
    tremola_tts_stream *stream;
    const char *text;
    State *state;
    int rc;
} CancelThreadArg;

static void *cancel_worker(void *ud) {
    CancelThreadArg *a = (CancelThreadArg *)ud;
    a->rc = tremola_tts_stream_synthesize(a->stream, a->text, on_pcm, a->state);
    return NULL;
}

typedef struct {
    uint32_t struct_size;
    const char *voice;
    const char *dict_path;
    int32_t timbre;
    int32_t speed;
    float rate;
    int32_t pitch;
    int32_t volume;
} legacy_params;

int main(int argc, char **argv) {
    const char *pack = argc > 1 ? argv[1] : NULL;
    const char *dict = argc > 2 ? argv[2] : NULL;
    int fails = 0;
    const char *long_text =
        "Привет, мир! Это проверка потокового синтеза речи на длинной фразе, "
        "и ещё одно предложение для оценки скорости и отмены. ";
    tremola_tts_params params;
    tremola_tts_engine *engine = NULL;
    tremola_tts_stream *stream = NULL;
    State st;
    uint64_t full_hash = 0;
    size_t full_len = 0;
    int16_t *full_buf = NULL;

    fails += check(tremola_tts_abi_version() == TREMOLA_TTS_ABI_VERSION, "abi version");
    fails += check(tremola_tts_version() != NULL && tremola_tts_version()[0] != 0, "version");

    tremola_tts_params_init(&params);
    fails += check(params.struct_size == sizeof(tremola_tts_params), "params struct_size");
    fails += check(params.timbre == -1 && params.speed == -1 && params.pitch == -1 && params.volume == -1, "params defaults");
    fails += check(params.chunk_samples == 1024, "params chunk default");
    tremola_tts_params_init_low_latency(&params);
    fails += check(params.chunk_samples == 256, "params low latency chunk");

    int rc = tremola_tts_engine_new(pack, &engine);
    if (rc != TREMOLA_TTS_OK) {
        fprintf(stderr, "engine_new: %s\n", tremola_tts_last_error());
        return 1;
    }
    fails += check(engine != NULL, "engine non-null");
    fails += check(tremola_tts_engine_sample_rate(engine) == 22050, "sample rate");
    fails += check(tremola_tts_engine_voice_count(engine) == 10, "voice count 10");
    fails += check(tremola_tts_engine_pack_id(engine) && tremola_tts_engine_pack_id(engine)[0], "pack id");
    fails += check(tremola_tts_engine_pack_name(engine) && tremola_tts_engine_pack_name(engine)[0], "pack name");
    fails += check(tremola_tts_engine_pack_version(engine) && strcmp(tremola_tts_engine_pack_version(engine), "0.1.0") == 0, "pack version");

    char *voices_json = NULL;
    fails += check(tremola_tts_list_voices(pack, &voices_json) == TREMOLA_TTS_OK && voices_json, "list voices");
    static const char *voice_ids[10] = {
        "diktor", "petrovich", "faraon", "gremlin", "kingkong",
        "mysh", "elfy", "titan", "pyero", "kapitan"
    };
    for (int i = 0; i < 10 && voices_json; i++) {
        char needle[64];
        snprintf(needle, sizeof(needle), "\"id\":\"%s\"", voice_ids[i]);
        fails += check(strstr(voices_json, needle) != NULL, needle);
    }
    tremola_tts_string_free(voices_json);
    char *null_voices = NULL;
    fails += check(tremola_tts_list_voices("/nonexistent-tremola-pack", &null_voices) == TREMOLA_TTS_ERR_IO, "missing pack io");

    tremola_tts_params_init(&params);
    params.chunk_samples = 1024;
    fails += check(tremola_tts_stream_new(engine, &params, &stream) == TREMOLA_TTS_OK && stream, "stream_new");
    state_init(&st);
    st.t0_ms = now_ms();
    rc = tremola_tts_stream_synthesize(stream, long_text, on_pcm, &st);
    fails += check(rc == TREMOLA_TTS_OK, "stream full ok");
    fails += check(tremola_tts_last_error()[0] == 0, "last_error cleared on success");
    fails += check(st.first_callback_ms >= 0.0 && st.first_callback_ms <= 50.0, "first callback <= 50 ms");
    fails += check(st.samples > 20000 && st.chunks > 10, "stream has audio");
    full_hash = st.hash;
    full_len = st.len;
    full_buf = st.buf;
    fprintf(stderr, "abi_smoke: first_callback_ms=%.3f chunks=%llu samples=%llu\n",
            st.first_callback_ms, (unsigned long long)st.chunks, (unsigned long long)st.samples);

    for (uint32_t chunk = 64; chunk <= 1024; chunk *= 4) {
        state_init(&st);
        tremola_tts_params p2;
        tremola_tts_params_init(&p2);
        p2.chunk_samples = chunk;
        tremola_tts_stream_free(stream);
        fails += check(tremola_tts_stream_new(engine, &p2, &stream) == TREMOLA_TTS_OK, "stream_new chunk");
        rc = tremola_tts_stream_synthesize(stream, long_text, on_pcm, &st);
        fails += check(rc == TREMOLA_TTS_OK, "chunk synth ok");
        fails += check(st.hash == full_hash && st.len == full_len, "chunk invariance hash/len");
        fails += check(st.chunks == (st.samples + chunk - 1) / chunk, "chunk count");
        state_free(&st);
    }

    int stops[4] = {1, 2, 3, 5};
    for (int i = 0; i < 4; i++) {
        tremola_tts_params p2;
        tremola_tts_params_init(&p2);
        p2.chunk_samples = 1024;
        tremola_tts_stream_free(stream);
        tremola_tts_stream_new(engine, &p2, &stream);
        state_init(&st);
        st.stop_after = stops[i];
        rc = tremola_tts_stream_synthesize(stream, long_text, on_pcm, &st);
        fails += check(rc == TREMOLA_TTS_ERR_CANCELLED, "callback cancel rc");
        fails += check(st.chunks == (uint64_t)stops[i], "callback cancel chunks");
        fails += check(st.len == (size_t)stops[i] * 1024, "callback cancel prefix len");
        fails += check(memcmp(st.buf, full_buf, st.len) == 0, "callback cancel prefix bytes");
        state_free(&st);
    }

    {
        tremola_tts_params p2;
        tremola_tts_params_init(&p2);
        p2.chunk_samples = 512;
        tremola_tts_stream_free(stream);
        tremola_tts_stream_new(engine, &p2, &stream);
        state_init(&st);
        pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
        pthread_cond_t cv = PTHREAD_COND_INITIALIZER;
        int first_seen = 0, cancel_done = 0;
        st.mu = &mu; st.cv = &cv; st.first_seen = &first_seen;
        st.cancel_done = &cancel_done;
        CancelThreadArg arg = { stream, long_text, &st, 0 };
        pthread_t th;
        pthread_create(&th, NULL, cancel_worker, &arg);
        pthread_mutex_lock(&mu);
        while (!first_seen) pthread_cond_wait(&cv, &mu);
        pthread_mutex_unlock(&mu);
        tremola_tts_stream_cancel(stream);
        pthread_mutex_lock(&mu);
        cancel_done = 1;
        pthread_cond_signal(&cv);
        pthread_mutex_unlock(&mu);
        pthread_join(th, NULL);
        fails += check(arg.rc == TREMOLA_TTS_ERR_CANCELLED, "thread cancel rc");
        fails += check(st.len == 512 && memcmp(st.buf, full_buf, 512) == 0, "thread cancel prefix");
        state_free(&st);
    }

    {
        tremola_tts_params p2;
        tremola_tts_params_init(&p2);
        p2.chunk_samples = 1024;
        tremola_tts_stream_free(stream);
        tremola_tts_stream_new(engine, &p2, &stream);
        state_init(&st);
        st.stream = stream;
        rc = tremola_tts_stream_synthesize(stream, long_text, on_pcm, &st);
        fails += check(rc == TREMOLA_TTS_OK, "busy outer ok");
        fails += check(st.busy_rc == TREMOLA_TTS_ERR_BUSY, "nested stream busy");
        state_free(&st);
    }

    {
        tremola_tts_params p2;
        tremola_tts_params_init(&p2);
        state_init(&st);
        tremola_tts_synthesize(engine, "Привет, мир!", &p2, on_pcm, &st);
        uint64_t base = st.hash;
        state_free(&st);
        for (int mode = 0; mode < 5; mode++) {
            tremola_tts_params_init(&p2);
            if (mode == 0) p2.timbre = 9;
            if (mode == 1) p2.speed = 0;
            if (mode == 2) p2.pitch = 100;
            if (mode == 3) p2.volume = 30;
            if (mode == 4) p2.rate = 2.0f;
            state_init(&st);
            rc = tremola_tts_synthesize(engine, "Привет, мир!", &p2, on_pcm, &st);
            fails += check(rc == TREMOLA_TTS_OK && st.samples > 0, "control render");
            fails += check(st.hash != base, "control changes output");
            state_free(&st);
        }
        uint64_t voices_hashes[10];
        for (int i = 0; i < 10; i++) {
            tremola_tts_params pv;
            tremola_tts_params_init(&pv);
            pv.voice = voice_ids[i];
            pv.chunk_samples = 512;
            state_init(&st);
            rc = tremola_tts_synthesize(engine, "Привет, мир!", &pv, on_pcm, &st);
            fails += check(rc == TREMOLA_TTS_OK && st.samples > 0, voice_ids[i]);
            voices_hashes[i] = st.hash;
            state_free(&st);
        }
        for (int i = 0; i < 10; i++)
            for (int j = i + 1; j < 10; j++)
                fails += check(voices_hashes[i] != voices_hashes[j], "voices produce distinct audio");
        tremola_tts_params pv;
        tremola_tts_params_init(&pv);
        pv.voice = "petrovich";
        state_init(&st);
        tremola_tts_synthesize(engine, "Привет, мир!", &pv, on_pcm, &st);
        uint64_t petro_auto = st.hash;
        state_free(&st);
        pv.engine = "allophon";
        state_init(&st);
        tremola_tts_synthesize(engine, "Привет, мир!", &pv, on_pcm, &st);
        fails += check(st.samples > 0, "petrovich ALLOPHON override renders");
        (void)petro_auto;
        state_free(&st);
        pv.voice = "diktor";
        pv.engine = "allophon";
        state_init(&st);
        tremola_tts_synthesize(engine, "Привет, мир!", &pv, on_pcm, &st);
        fails += check(st.hash == voices_hashes[0], "diktor ALLOPHON equals default");
        state_free(&st);
    }

    {
        tremola_tts_params p2;
        tremola_tts_params_init(&p2);
        state_init(&st);
        rc = tremola_tts_synthesize(engine, "{ Тембр 9 Скорость 0 } Привет, мир!", &p2, on_pcm, &st);
        fails += check(rc == TREMOLA_TTS_OK && st.samples > 0, "text commands");
        state_free(&st);
        if (dict) {
            tremola_tts_params_init(&p2);
            p2.dict_path = dict;
            state_init(&st);
            tremola_tts_synthesize(engine, "привет", &p2, on_pcm, &st);
            uint64_t with_dict = st.hash;
            state_free(&st);
            p2.dict_path = NULL;
            state_init(&st);
            tremola_tts_synthesize(engine, "привет", &p2, on_pcm, &st);
            uint64_t without_dict = st.hash;
            state_free(&st);
            fails += check(with_dict != without_dict, "dictionary changes output");
        }
        legacy_params lp;
        lp.struct_size = (uint32_t)sizeof(lp);
        lp.voice = "diktor";
        lp.dict_path = NULL;
        lp.timbre = -1;
        lp.speed = -1;
        lp.rate = 0.0f;
        lp.pitch = -1;
        lp.volume = -1;
        tremola_tts_stream_free(stream);
        stream = NULL;
        rc = tremola_tts_stream_new(engine, (const tremola_tts_params *)&lp, &stream);
        fails += check(rc == TREMOLA_TTS_OK && stream, "legacy prefix params");
        if (stream) {
            state_init(&st);
            rc = tremola_tts_stream_synthesize(stream, "Привет", on_pcm, &st);
            fails += check(rc == TREMOLA_TTS_OK && st.samples > 0, "legacy prefix synth");
            state_free(&st);
        }
        tremola_tts_params bad;
        tremola_tts_params_init(&bad);
        bad.struct_size = 40;
        tremola_tts_stream *bs = NULL;
        fails += check(tremola_tts_stream_new(engine, &bad, &bs) == TREMOLA_TTS_ERR_INVALID, "small struct_size rejected");
        tremola_tts_params_init(&bad);
        bad.voice = "nobody";
        fails += check(tremola_tts_stream_new(engine, &bad, &bs) == TREMOLA_TTS_ERR_INVALID, "unknown voice rejected");
        fails += check(tremola_tts_last_error()[0] != 0, "last_error set on failure");
        fails += check(tremola_tts_synthesize(engine, "Привет", &p2, NULL, NULL) == TREMOLA_TTS_ERR_INVALID, "null callback rejected");
    }

    tremola_tts_stream_free(stream);
    tremola_tts_engine_free(engine);
    free(full_buf);
    if (fails) {
        fprintf(stderr, "abi_smoke FAILED: %d checks\n", fails);
        return 1;
    }
    printf("abi_smoke ok\n");
    return 0;
}
