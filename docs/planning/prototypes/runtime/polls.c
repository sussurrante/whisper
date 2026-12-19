// Item 2: dlopen libwsp_native.so, record timestamps of every abort poll / progress callback.
// usage: polls <lib> <model> <file> <threads> <abort_ms|-1> [after_first_poll_ms]
//   abort_ms>=0: a timer thread sets the abort flag at call_start+abort_ms (ms) ; after_first_poll_ms>=0 instead sets it
//   that many ms after the first abort poll is observed.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

static long status_kb(const char *key) { FILE *f = fopen("/proc/self/status", "r"); char l[256]; long v = -1; size_t n = strlen(key);
  while (f && fgets(l, sizeof l, f)) if (!strncmp(l, key, n)) { v = atol(l + n); break; } if (f) fclose(f); return v; }
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e3 + t.tv_nsec / 1e6; }
#define MAXP 200000
static double polls[MAXP]; static int npolls;
static double progs[1024]; static int pcts[1024]; static int nprog;
static atomic_int flag; static double t_flag_set = -1, t_start;
static double abort_ms = -1, after_first = -1;

static bool abort_cb(void *ud) {
  double t = now();
  if (npolls < MAXP) polls[npolls++] = t;
  return atomic_load(&flag);
}
static void prog_cb(int p, void *ud) { double t = now(); if (nprog < 1024) { progs[nprog] = t; pcts[nprog++] = p; } }
static void *timer(void *a) {
  if (after_first >= 0) {
    while (npolls == 0) usleep(200);
    double target = polls[0] + after_first;
    while (now() < target) usleep(200);
  } else {
    double target = t_start + abort_ms;
    while (now() < target) usleep(200);
  }
  t_flag_set = now(); atomic_store(&flag, 1); return 0;
}
typedef struct wsp_model wsp_model;
int main(int argc, char **argv) {
  void *h = dlopen(argv[1], RTLD_NOW); if (!h) { fprintf(stderr, "%s\n", dlerror()); return 1; }
  wsp_model *(*load)(const char *, char **) = dlsym(h, "wsp_model_load");
  char *(*tr)(wsp_model *, const char *, const char *, void *, void *, void *) = dlsym(h, "wsp_transcribe_path");
  void (*sfree)(char *) = dlsym(h, "wsp_string_free");
  char *err = 0; wsp_model *m = load(argv[2], &err); if (!m) { fprintf(stderr, "load fail %s\n", err); return 2; }
  char opts[64]; snprintf(opts, sizeof opts, "{\"threads\":%s}", argv[4]);
  abort_ms = atof(argv[5]); if (argc > 6) after_first = atof(argv[6]);
  pthread_t th; t_start = now();
  if (abort_ms >= 0 || after_first >= 0) pthread_create(&th, 0, timer, 0);
  char *r = tr(m, argv[3], opts, prog_cb, abort_cb, 0);
  double t_end = now();
  // gaps
  double maxgap = 0, gaps_sum = 0; int maxi = 0;
  static double g[MAXP];
  for (int i = 1; i < npolls; i++) { g[i-1] = polls[i] - polls[i-1]; if (g[i-1] > maxgap) { maxgap = g[i-1]; maxi = i; } gaps_sum += g[i-1]; }
  int ng = npolls > 1 ? npolls - 1 : 0;
  int cmp(const void *a, const void *b) { double x = *(double*)a, y = *(double*)b; return (x > y) - (x < y); }
  qsort(g, ng, sizeof(double), cmp);
  double p50 = ng ? g[ng/2] : 0, p95 = ng ? g[(int)(ng*0.95)] : 0;
  char *diag = strstr(r, "\"diag\""); 
  printf("{\"polls\":%d,\"progress_calls\":%d,\"total_ms\":%.1f,\"first_poll_ms\":%.1f,\"last_poll_ms\":%.1f,\"gap_max_ms\":%.1f,\"gap_max_at_ms\":%.1f,\"gap_p50_ms\":%.1f,\"gap_p95_ms\":%.1f,\"gap_mean_ms\":%.1f,",
         npolls, nprog, t_end - t_start, npolls ? polls[0] - t_start : -1, npolls ? polls[npolls-1] - t_start : -1, maxgap, maxi ? polls[maxi] - t_start : 0, p50, p95, ng ? gaps_sum / ng : 0);
  if (t_flag_set >= 0) printf("\"flag_set_ms\":%.1f,\"abort_latency_ms\":%.1f,", t_flag_set - t_start, t_end - t_flag_set);
  printf("\"progress\":[");
  for (int i = 0; i < nprog; i++) printf("%s[%d,%.1f]", i ? "," : "", pcts[i], progs[i] - t_start);
  printf("],\"result\":\"%s\"", strstr(r, "\"ok\":false") ? "error" : "ok");
  if (diag) printf(",%.*s", (int)strlen(diag) - 1, diag); else printf(",\"diag\":null");
  { char *e = strstr(r, "\"error\""); if (e) printf(",%.*s", (int)strlen(e) - 1, e); }
  printf(",\"vmhwm_kb\":%ld,\"vmrss_kb\":%ld}\n", status_kb("VmHWM:"), status_kb("VmRSS:"));
  sfree(r); return 0;
}
