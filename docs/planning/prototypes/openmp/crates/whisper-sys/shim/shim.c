// Project-owned shim. The only code that touches whisper.cpp's by-value structs.
// Pinned to whisper.cpp v1.9.6: wsp_shim_check_version() must be called at load.
#include <stdbool.h>
#include <string.h>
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
    return whisper_full(ctx, p, samples, n_samples);
}
