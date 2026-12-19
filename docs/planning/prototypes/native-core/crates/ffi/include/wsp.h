/* Spike C ABI of the Native core. JSON in, JSON out; callbacks are the only typed surface.
 * Every char* returned must be released with wsp_string_free. */
typedef struct wsp_model wsp_model;
typedef void (*wsp_progress_cb)(int percent, void *user_data);
typedef bool (*wsp_abort_cb)(void *user_data);

char *wsp_info(void);
wsp_model *wsp_model_load(const char *path, char **error_json);
void wsp_model_free(wsp_model *model);
char *wsp_transcribe_path(wsp_model *model, const char *path, const char *options_json,
                          wsp_progress_cb progress, wsp_abort_cb abort_cb, void *user_data);
char *wsp_transcribe_buffer(wsp_model *model, const unsigned char *data, size_t len, const char *options_json,
                            wsp_progress_cb progress, wsp_abort_cb abort_cb, void *user_data);
char *wsp_transcribe_samples(wsp_model *model, const float *samples, size_t n, const char *options_json,
                             wsp_progress_cb progress, wsp_abort_cb abort_cb, void *user_data);
void wsp_string_free(char *s);
