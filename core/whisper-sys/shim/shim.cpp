/* The Native core's shim: the only code that touches whisper.cpp's by-value structs
 * (ADR 0002). Every field of both param structs is assigned here, explicitly, and never
 * left to an upstream default (ADR 0010). Pinned to the engine commit in ../engine.pin.
 *
 * It is C++ so that every entry point can catch what the engine throws (bad_alloc, bad
 * arguments): a C++ exception unwinding into Rust aborts the host process. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <atomic>
#include <exception>
#include <mutex>
#include <string>
#include "whisper.h"
#ifdef WSP_OPENMP
#include <omp.h>
#endif

extern "C" {

/* An engine bump that adds, moves or resizes a field changes these sizes and fails the
 * build, until someone has reviewed the Decoding profile below against the new layout. */
#if UINTPTR_MAX == 0xFFFFFFFFFFFFFFFFu
static_assert(sizeof(struct whisper_full_params) == 304, "whisper_full_params layout moved: review the Decoding profile (ADR 0010)");
static_assert(sizeof(struct whisper_context_params) == 48, "whisper_context_params layout moved: review the Decoding profile (ADR 0010)");
static_assert(sizeof(whisper_vad_params) == 24, "whisper_vad_params layout moved: review the Decoding profile (ADR 0010)");
static_assert(offsetof(struct whisper_full_params, beam_search) == 148, "whisper_full_params layout moved");
static_assert(offsetof(struct whisper_full_params, vad_params) == 280, "whisper_full_params layout moved");
#else
#error "the Native core targets 64-bit hosts only; the struct-size assertions are written for LP64"
#endif

#ifdef WSP_OPENMP
/* LLVM libomp's own settings API (declared here: GCC's omp.h, which ggml sees, has no kmp_*). */
void kmp_set_defaults(const char * settings);
#endif


/* Configure our OpenMP runtime before its first parallel region. libomp is statically
 * inside this library, so this touches no one else's runtime, and unlike setenv() it is
 * safe to call while a host's other threads are running. A negative blocktime leaves
 * libomp's own default (200 ms of spinning after a parallel region, or the host's
 * KMP_BLOCKTIME). Either way the runtime is initialised here, at engine start-up, so its
 * settings (KMP_*, OMP_*) are read once, on this call, and not on whichever thread happens
 * to run the first parallel region. Without OpenMP in the build this does nothing. */
void wsp_shim_openmp_init(int blocktime_ms) {
#ifdef WSP_OPENMP
    if (blocktime_ms >= 0) {
        char settings[48];
        snprintf(settings, sizeof settings, "KMP_BLOCKTIME=%d", blocktime_ms);
        kmp_set_defaults(settings);
    } else {
        (void) omp_get_max_threads();
    }
#else
    (void) blocktime_ms;
#endif
}

/* How many threads a parallel region of `requested` really gets. A host's environment can cap
 * a team (OMP_THREAD_LIMIT, KMP_ALL_THREADS, OMP_DYNAMIC, OMP_MAX_ACTIVE_LEVELS...) and the
 * Transcript follows the team that ran, not the number asked for, so Diagnostics must report
 * this one. Those limits are fixed in the runtime when it initialises, from the environment,
 * and kmp_set_defaults can't raise them for the thread that initialised it, so they are
 * measured, not overridden. Without OpenMP the engine's own pool gives what was asked. */
int wsp_shim_openmp_team_size(int requested) {
#ifdef WSP_OPENMP
    int got = 1;
    #pragma omp parallel num_threads(requested)
    {
        #pragma omp single
        got = omp_get_num_threads();
    }
    return got;
#else
    return requested;
#endif
}

/* The engine's logs are silenced. The KV cache lines are the one thing measurement wants
 * from them: `wsp_shim_capture_kv_logs(1)` keeps those lines (and only those) for
 * `wsp_shim_take_kv_logs`. Off by default; for the core's tests and examples. */
static std::mutex g_kv_mutex;
static std::string g_kv_log;
static std::atomic<bool> g_kv_capture(false);

static void silent_log(enum ggml_log_level level, const char * text, void * ud) {
    (void) level; (void) ud;
    if (g_kv_capture.load() && text && (strstr(text, "kv ") || strstr(text, "recreating KV cache"))) {
        std::lock_guard<std::mutex> lock(g_kv_mutex);
        if (g_kv_log.size() < 65536) g_kv_log += text;
    }
}

void wsp_shim_capture_kv_logs(int on) {
    g_kv_capture.store(on != 0);
}

size_t wsp_shim_take_kv_logs(char * out, size_t cap) {
    std::lock_guard<std::mutex> lock(g_kv_mutex);
    size_t n = g_kv_log.size() < cap ? g_kv_log.size() : cap;
    memcpy(out, g_kv_log.data(), n);
    g_kv_log.clear();
    return n;
}

void wsp_shim_silence_logs(void) {
    whisper_log_set(silent_log, NULL);
}

/* The Decoding profile's context half. No field is left to whisper_context_default_params(). */
static struct whisper_context_params context_params(void) {
    struct whisper_context_params cp;
    memset(&cp, 0, sizeof cp);
    cp.use_gpu              = false;
    cp.flash_attn           = true;
    cp.gpu_device           = 0;
    cp.dtw_token_timestamps = false;
    cp.dtw_aheads_preset    = WHISPER_AHEADS_NONE;
    cp.dtw_n_top            = -1;
    cp.dtw_aheads.n_heads   = 0;
    cp.dtw_aheads.heads     = NULL;
    cp.dtw_mem_size         = 1024u * 1024u * 128u;
    return cp;
}

/* The Decoding profile's transcription half. The caller's transcription options fill
 * n_threads, language and initial_prompt; every other field is the profile. */
static struct whisper_full_params full_params(int n_threads, const char * language, const char * initial_prompt,
                                              bool (*abort_cb)(void *), void * abort_ud) {
    struct whisper_full_params p;
    memset(&p, 0, sizeof p);
    p.strategy             = WHISPER_SAMPLING_BEAM_SEARCH;
    p.n_threads            = n_threads;
    p.n_max_text_ctx       = 16384;
    p.offset_ms            = 0;
    p.duration_ms          = 0;
    p.translate            = false;
    p.no_context           = true;
    p.no_timestamps        = false;
    p.single_segment       = false;
    p.print_special        = false;
    p.print_progress       = false;
    p.print_realtime       = false;
    p.print_timestamps     = false;
    p.token_timestamps     = false;
    p.thold_pt             = 0.01f;
    p.thold_ptsum          = 0.01f;
    p.max_len              = 0;
    p.split_on_word        = false;
    p.max_tokens           = 0;
    p.debug_mode           = false;
    p.audio_ctx            = 0;
    p.tdrz_enable          = false;
    p.suppress_regex       = NULL;
    p.initial_prompt       = initial_prompt;
    p.carry_initial_prompt = false;
    p.prompt_tokens        = NULL;
    p.prompt_n_tokens      = 0;
    p.language             = language;
    p.detect_language      = false;
    p.suppress_blank       = true;
    p.suppress_nst         = false;
    p.temperature          = 0.0f;
    p.max_initial_ts       = 1.0f;
    p.length_penalty       = -1.0f;
    p.temperature_inc      = 0.2f;
    p.entropy_thold        = 2.4f;
    p.logprob_thold        = -1.0f;
    p.no_speech_thold      = 0.6f;
    p.greedy.best_of       = 5;
    p.beam_search.beam_size = 5;
    p.beam_search.patience = -1.0f;
    p.new_segment_callback           = NULL;
    p.new_segment_callback_user_data = NULL;
    p.progress_callback              = NULL;
    p.progress_callback_user_data    = NULL;
    p.encoder_begin_callback         = NULL;
    p.encoder_begin_callback_user_data = NULL;
    p.abort_callback                 = abort_cb; /* the core's poll: the timeout and the host's abort hook */
    p.abort_callback_user_data       = abort_ud;
    p.logits_filter_callback         = NULL;
    p.logits_filter_callback_user_data = NULL;
    p.grammar_rules        = NULL;
    p.n_grammar_rules      = 0;
    p.i_start_rule         = 0;
    p.grammar_penalty      = 100.0f;
    p.vad                  = false;
    p.vad_model_path       = NULL;
    p.vad_params.threshold               = 0.5f;
    p.vad_params.min_speech_duration_ms  = 250;
    p.vad_params.min_silence_duration_ms = 100;
    p.vad_params.max_speech_duration_s   = 3.402823466e+38f;
    p.vad_params.speech_pad_ms           = 30;
    p.vad_params.samples_overlap         = 0.1f;
    return p;
}

/* The upstream file loader reports every read as complete, even at EOF, so a truncated
 * model loads and then transcribes to nothing. This loader reads the same bytes but
 * records a short read, which the caller turns into `model_corrupt`. */
struct file_loader {
    FILE * f;
    bool   short_read;
    int    eof_reads; /* empty 4-byte reads at EOF */
};

struct whisper_context * wsp_shim_init(const char * path, int * short_read) {
    *short_read = 0;
    try {
        file_loader fl = { fopen(path, "rb"), false, 0 };
        if (!fl.f) return NULL;
        whisper_model_loader loader;
        memset(&loader, 0, sizeof loader);
        loader.context = &fl;
        loader.read = [](void * ctx, void * out, size_t n) -> size_t {
            file_loader * l = (file_loader *) ctx;
            size_t got = fread(out, 1, n, l->f);
            if (got < n) {
                /* A healthy file ends with upstream's probe for one more tensor header: three
                 * 4-byte reads that find nothing. Anything else short is a truncated file. */
                if (got > 0 || n != 4 || l->eof_reads >= 3) l->short_read = true;
                else l->eof_reads++;
                memset((char *) out + got, 0, n - got);
            }
            return n; /* as upstream does: callers ignore short counts; we recorded it */
        };
        loader.eof   = [](void * ctx) -> bool { file_loader * l = (file_loader *) ctx; return !l->f || feof(l->f) != 0; };
        loader.close = [](void * ctx) { file_loader * l = (file_loader *) ctx; if (l->f) { fclose(l->f); l->f = NULL; } };
        struct whisper_context * ctx = whisper_init_with_params(&loader, context_params());
        if (fl.f) fclose(fl.f); /* some upstream failure paths never call close */
        *short_read = fl.short_read ? 1 : 0;
        if (ctx && fl.short_read) { whisper_free(ctx); return NULL; }
        return ctx;
    } catch (...) {
        return NULL;
    }
}

/* `abort_cb` is polled by the engine at its checkpoints, on the calling thread, and a true
 * return ends the run with a negative code. It must not unwind (the Rust side catches). */
int wsp_shim_full(struct whisper_context * ctx, const float * samples, int n_samples,
                  int n_threads, const char * language, const char * initial_prompt,
                  bool (*abort_cb)(void *), void * abort_ud) {
    try {
        return whisper_full(ctx, full_params(n_threads, language, initial_prompt, abort_cb, abort_ud), samples, n_samples);
    } catch (...) {
        return -100;
    }
}

/* Language pre-detection (ADR 0007): a mel over the first 30 s only, then one encoder pass.
 * Returns the language id (or a negative engine error) and its probability. */
int wsp_shim_detect_language(struct whisper_context * ctx, const float * samples, int n_samples,
                             int n_threads, float * probability) {
    enum { WINDOW = 16000 * 30, MAX_LANGS = 256 };
    try {
        float probs[MAX_LANGS];
        memset(probs, 0, sizeof probs);
        if (whisper_lang_max_id() + 1 > MAX_LANGS) return -1;
        if (whisper_pcm_to_mel(ctx, samples, n_samples < WINDOW ? n_samples : WINDOW, n_threads) != 0) return -2;
        int id = whisper_lang_auto_detect(ctx, 0, n_threads, probs);
        if (id >= 0) *probability = probs[id];
        return id;
    } catch (...) {
        return -3;
    }
}

/* The effective profile as JSON, every field of both structs, for the Native core's test
 * against ADR 0010's table. Returns the length needed (excluding NUL); truncates to cap. */
static const char * q(const char * s, char * buf, size_t n) {
    if (!s) return "null";
    size_t o = 0;
    buf[o++] = '"';
    for (; *s && o + 7 < n; s++) {
        unsigned char c = (unsigned char) *s;
        if (c == '"' || c == '\\') { buf[o++] = '\\'; buf[o++] = (char) c; }
        else if (c < 0x20) { o += (size_t) snprintf(buf + o, n - o, "\\u%04x", c); }
        else buf[o++] = (char) c;
    }
    buf[o++] = '"';
    buf[o] = 0;
    return buf;
}

size_t wsp_shim_profile_json(int n_threads, const char * language, const char * initial_prompt, char * out, size_t cap) {
    struct whisper_full_params p = full_params(n_threads, language, initial_prompt, NULL, NULL);
    struct whisper_context_params c = context_params();
    char b1[256], b2[256], b3[256], b4[256];
#define B(x) ((x) ? "true" : "false")
#define NN(x) ((x) ? "true" : "false")
    return (size_t) snprintf(out, cap,
        "{\"full\":{"
        "\"strategy\":\"%s\",\"n_threads\":%d,\"n_max_text_ctx\":%d,\"offset_ms\":%d,\"duration_ms\":%d,"
        "\"translate\":%s,\"no_context\":%s,\"no_timestamps\":%s,\"single_segment\":%s,"
        "\"print_special\":%s,\"print_progress\":%s,\"print_realtime\":%s,\"print_timestamps\":%s,"
        "\"token_timestamps\":%s,\"thold_pt\":%.9g,\"thold_ptsum\":%.9g,\"max_len\":%d,\"split_on_word\":%s,\"max_tokens\":%d,"
        "\"debug_mode\":%s,\"audio_ctx\":%d,\"tdrz_enable\":%s,\"suppress_regex\":%s,"
        "\"initial_prompt\":%s,\"carry_initial_prompt\":%s,\"prompt_tokens\":%s,\"prompt_n_tokens\":%d,"
        "\"language\":%s,\"detect_language\":%s,\"suppress_blank\":%s,\"suppress_nst\":%s,"
        "\"temperature\":%.9g,\"max_initial_ts\":%.9g,\"length_penalty\":%.9g,"
        "\"temperature_inc\":%.9g,\"entropy_thold\":%.9g,\"logprob_thold\":%.9g,\"no_speech_thold\":%.9g,"
        "\"best_of\":%d,\"beam_size\":%d,\"patience\":%.9g,"
        "\"new_segment_callback\":%s,\"progress_callback\":%s,\"encoder_begin_callback\":%s,"
        "\"abort_callback\":%s,\"logits_filter_callback\":%s,"
        "\"grammar_rules\":%s,\"n_grammar_rules\":%zu,\"i_start_rule\":%zu,\"grammar_penalty\":%.9g,"
        "\"vad\":%s,\"vad_model_path\":%s,"
        "\"vad_threshold\":%.9g,\"vad_min_speech_duration_ms\":%d,\"vad_min_silence_duration_ms\":%d,"
        "\"vad_max_speech_duration_s\":%.9g,\"vad_speech_pad_ms\":%d,\"vad_samples_overlap\":%.9g},"
        "\"context\":{"
        "\"use_gpu\":%s,\"flash_attn\":%s,\"gpu_device\":%d,\"dtw_token_timestamps\":%s,"
        "\"dtw_aheads_preset\":%d,\"dtw_n_top\":%d,\"dtw_n_heads\":%zu,\"dtw_mem_size\":%zu}}",
        p.strategy == WHISPER_SAMPLING_BEAM_SEARCH ? "beam_search" : "greedy",
        p.n_threads, p.n_max_text_ctx, p.offset_ms, p.duration_ms,
        B(p.translate), B(p.no_context), B(p.no_timestamps), B(p.single_segment),
        B(p.print_special), B(p.print_progress), B(p.print_realtime), B(p.print_timestamps),
        B(p.token_timestamps), (double) p.thold_pt, (double) p.thold_ptsum, p.max_len, B(p.split_on_word), p.max_tokens,
        B(p.debug_mode), p.audio_ctx, B(p.tdrz_enable), q(p.suppress_regex, b1, sizeof b1),
        q(p.initial_prompt, b2, sizeof b2), B(p.carry_initial_prompt), p.prompt_tokens ? "true" : "null", p.prompt_n_tokens,
        q(p.language, b3, sizeof b3), B(p.detect_language), B(p.suppress_blank), B(p.suppress_nst),
        (double) p.temperature, (double) p.max_initial_ts, (double) p.length_penalty,
        (double) p.temperature_inc, (double) p.entropy_thold, (double) p.logprob_thold, (double) p.no_speech_thold,
        p.greedy.best_of, p.beam_search.beam_size, (double) p.beam_search.patience,
        NN(p.new_segment_callback), NN(p.progress_callback), NN(p.encoder_begin_callback),
        NN(p.abort_callback), NN(p.logits_filter_callback),
        p.grammar_rules ? "true" : "null", p.n_grammar_rules, p.i_start_rule, (double) p.grammar_penalty,
        B(p.vad), q(p.vad_model_path, b4, sizeof b4),
        (double) p.vad_params.threshold, p.vad_params.min_speech_duration_ms, p.vad_params.min_silence_duration_ms,
        (double) p.vad_params.max_speech_duration_s, p.vad_params.speech_pad_ms, (double) p.vad_params.samples_overlap,
        B(c.use_gpu), B(c.flash_attn), c.gpu_device, B(c.dtw_token_timestamps),
        (int) c.dtw_aheads_preset, c.dtw_n_top, c.dtw_aheads.n_heads, c.dtw_mem_size);
#undef B
#undef NN
}

/* Forwarders for the few whisper.cpp functions the Rust side calls. The partial link
 * (ADR 0006) leaves only `wsp_shim_*` global, so a host that also links whisper.cpp (or
 * whisper-rs) never meets a duplicate `whisper_*`: nothing of the engine's own is visible. */
void wsp_shim_free(struct whisper_context * ctx) { whisper_free(ctx); }
const char * wsp_shim_system_info(void) { return whisper_print_system_info(); }
int wsp_shim_is_multilingual(struct whisper_context * ctx) { return whisper_is_multilingual(ctx); }
int wsp_shim_n_segments(struct whisper_context * ctx) { return whisper_full_n_segments(ctx); }
int64_t wsp_shim_segment_t0(struct whisper_context * ctx, int i) { return whisper_full_get_segment_t0(ctx, i); }
int64_t wsp_shim_segment_t1(struct whisper_context * ctx, int i) { return whisper_full_get_segment_t1(ctx, i); }
const char * wsp_shim_segment_text(struct whisper_context * ctx, int i) { return whisper_full_get_segment_text(ctx, i); }
int wsp_shim_full_lang_id(struct whisper_context * ctx) { return whisper_full_lang_id(ctx); }
const char * wsp_shim_lang_str(int id) { return whisper_lang_str(id); }
int wsp_shim_lang_id(const char * lang) { return whisper_lang_id(lang); }

} /* extern "C" */
