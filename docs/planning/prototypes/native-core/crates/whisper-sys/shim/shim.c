// Project-owned shim. The only code that touches whisper.cpp's by-value structs.
// Pinned to whisper.cpp v1.9.6: wsp_shim_check_version() must be called at load.
#include <stdbool.h>
#include <string.h>
#include <stdlib.h>
#include <stdio.h>
#include <time.h>
#include "whisper.h"

#define WSP_PINNED_WHISPER_VERSION "1.9.6"

static void wsp_silent_log(enum ggml_log_level level, const char * text, void * ud) {
    (void) level; (void) text; (void) ud;
}

int wsp_shim_check_version(void) {
    return strcmp(whisper_version(), WSP_PINNED_WHISPER_VERSION) == 0 ? 0 : -1;
}

void wsp_shim_silence_logs(void) {
    whisper_log_set(wsp_silent_log, NULL);
}

struct whisper_context * wsp_shim_init(const char * path) {
    struct whisper_context_params cp = whisper_context_default_params();
    cp.use_gpu = false;
    cp.flash_attn = true;      // pinned explicitly: output-affecting (ticket 08)
    cp.dtw_token_timestamps = false;
    return whisper_init_from_file_with_params(path, cp);
}

int wsp_shim_full(struct whisper_context * ctx, const float * samples, int n_samples,
                  int n_threads, const char * language, const char * initial_prompt,
                  whisper_progress_callback progress_cb, void * progress_ud,
                  ggml_abort_callback abort_cb, void * abort_ud) {
    struct whisper_full_params p = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
    p.n_threads        = n_threads;
    p.language         = language;          // "auto" lets whisper detect
    p.detect_language  = false;
    p.translate        = false;
    p.initial_prompt   = initial_prompt;    // may be NULL
    p.print_progress   = false;
    p.print_realtime   = false;
    p.print_timestamps = false;
    p.print_special    = false;
    p.progress_callback           = progress_cb;
    p.progress_callback_user_data = progress_ud;
    p.abort_callback              = abort_cb;
    p.abort_callback_user_data    = abort_ud;
    if (getenv("WSP_SUPPRESS_NST"))   p.suppress_nst   = atoi(getenv("WSP_SUPPRESS_NST")) != 0;
    if (getenv("WSP_SUPPRESS_BLANK")) p.suppress_blank = atoi(getenv("WSP_SUPPRESS_BLANK")) != 0;
    if (getenv("WSP_MAXLEN")) { p.token_timestamps = true; p.max_len = atoi(getenv("WSP_MAXLEN")); p.split_on_word = false; }
    if (getenv("WSP_PREDETECT") && strcmp(language, "auto") == 0) {
        struct timespec a, b; clock_gettime(CLOCK_MONOTONIC, &a);
        float probs[256] = {0};
        whisper_pcm_to_mel(ctx, samples, n_samples < 480000 ? n_samples : 480000, p.n_threads);
        int id = whisper_lang_auto_detect(ctx, 0, p.n_threads, probs);
        clock_gettime(CLOCK_MONOTONIC, &b);
        fprintf(stderr, "[predetect] id=%d (%s) p=%.4f took %.1f ms\n", id, whisper_lang_str(id), probs[id], (b.tv_sec-a.tv_sec)*1e3+(b.tv_nsec-a.tv_nsec)/1e6);
        p.language = whisper_lang_str(id);
    }
    int rc = whisper_full(ctx, p, samples, n_samples);
    if (getenv("WSP_DUMP")) {
        fprintf(stderr, "[dump] rc=%d lang_arg=%s multilingual=%d full_lang_id=%d (%s) suppress_nst=%d suppress_blank=%d n_samples=%d (%.3fs)\n", rc, language, whisper_is_multilingual(ctx), whisper_full_lang_id(ctx), whisper_full_lang_id(ctx) >= 0 && whisper_lang_str(whisper_full_lang_id(ctx)) ? whisper_lang_str(whisper_full_lang_id(ctx)) : "?", p.suppress_nst, p.suppress_blank, n_samples, n_samples/16000.0);
        int n = whisper_full_n_segments(ctx);
        for (int i = 0; i < n; i++) {
            fprintf(stderr, "[dump] seg %d t0=%lld t1=%lld nsp=%.3f text=<%s>\n", i, (long long) whisper_full_get_segment_t0(ctx, i), (long long) whisper_full_get_segment_t1(ctx, i), whisper_full_get_segment_no_speech_prob(ctx, i), whisper_full_get_segment_text(ctx, i));
            if (getenv("WSP_DUMP_TOKENS")) { int nt = whisper_full_n_tokens(ctx, i); for (int j = 0; j < nt; j++) { whisper_token_data d = whisper_full_get_token_data(ctx, i, j); const char * tt = whisper_full_get_token_text(ctx, i, j); fprintf(stderr, "[tok] seg%d id=%d p=%.3f <", i, d.id, d.p); for (const unsigned char * c = (const unsigned char *) tt; *c; c++) { if (*c < 0x20 || *c >= 0x7f) fprintf(stderr, "\\x%02x", *c); else fputc(*c, stderr); } fprintf(stderr, ">\n"); } }
        }
    }
    if (getenv("WSP_PROBS")) {
        int nl = whisper_lang_max_id() + 1;
        float probs[256] = {0};
        struct timespec a, b; clock_gettime(CLOCK_MONOTONIC, &a);
        int id = whisper_lang_auto_detect(ctx, 0, p.n_threads, probs);
        clock_gettime(CLOCK_MONOTONIC, &b);
        fprintf(stderr, "[probs] separate whisper_lang_auto_detect -> id=%d (%s) took %.1f ms; top:", id, id>=0?whisper_lang_str(id):"?", (b.tv_sec-a.tv_sec)*1e3+(b.tv_nsec-a.tv_nsec)/1e6);
        for (int k = 0; k < nl; k++) if (probs[k] > 0.01f) fprintf(stderr, " %s=%.4f", whisper_lang_str(k), probs[k]);
        fprintf(stderr, "\n");
    }
    return rc;
}
