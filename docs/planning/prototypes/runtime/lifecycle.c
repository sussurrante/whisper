// Item 4c: load large-v3-turbo, transcribe, free, load base, transcribe, free; RSS at each step.
// usage: lifecycle <lib> <fileA> <modelA> <modelB> [trim]
#define _GNU_SOURCE
#include <dlfcn.h>
#include <malloc.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static long st(const char *key) { FILE *f = fopen("/proc/self/status", "r"); char l[256]; long v = -1; size_t n = strlen(key);
  while (f && fgets(l, sizeof l, f)) if (!strncmp(l, key, n)) { v = atol(l + n); break; } if (f) fclose(f); return v; }
static void rep(const char *what) { printf("%-34s rss=%7ld kB  hwm=%7ld kB  (RssAnon=%ld RssFile=%ld)\n", what, st("VmRSS:"), st("VmHWM:"), st("RssAnon:"), st("RssFile:")); fflush(stdout); }
typedef struct wsp_model wsp_model;
int main(int argc, char **argv) {
  void *h = dlopen(argv[1], RTLD_NOW);
  wsp_model *(*load)(const char *, char **) = dlsym(h, "wsp_model_load");
  void (*mfree)(wsp_model *) = dlsym(h, "wsp_model_free");
  char *(*tr)(wsp_model *, const char *, const char *, void *, void *, void *) = dlsym(h, "wsp_transcribe_path");
  void (*sfree)(char *) = dlsym(h, "wsp_string_free");
  int trim = argc > 5;
  rep("start (after dlopen)");
  for (int round = 0; round < 2; round++) {
    const char *mp = argv[3 + round]; char *err = 0; char b[200];
    wsp_model *m = load(mp, &err); snprintf(b, sizeof b, "loaded %s", strrchr(mp, '/') + 1); rep(b);
    char *r = tr(m, argv[2], "{\"threads\":4}", 0, 0, 0); sfree(r); rep("  after transcribe #1");
    r = tr(m, argv[2], "{\"threads\":4}", 0, 0, 0); sfree(r); rep("  after transcribe #2");
    mfree(m); rep("  after wsp_model_free");
    if (trim) { malloc_trim(0); rep("  after malloc_trim(0)"); }
  }
}
