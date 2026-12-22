# whisper.cpp: `abort_callback` is not polled inside an encoder (or decoder) pass

> **Evidence pack, not a post.** ggml-org/whisper.cpp's [AI usage policy](https://github.com/ggml-org/whisper.cpp/blob/master/CONTRIBUTING.md) (item 4) forbids AI-written bug reports and feature requests. Everything below is facts, line references and a reproduction an agent checked against the pinned source; the maintainer reads it, repeats the checks they care about, and writes the report in their own words. Do not paste this text. Include no diff (ADR 0001: a PR only for a small change the maintainer wrote).

Status: **not yet reported** ([#16](https://github.com/sussurrante/whisper/issues/16) Q16: "report the encoder-abort gap to whisper.cpp"; ADR 0001). Register row: [`docs/upstream.md`](../upstream.md), "`whisper_full` polls the abort callback only after a whole encoder pass and after each decoder step...".

## Where to post

This gap is already filed: **[ggml-org/whisper.cpp#3718](https://github.com/ggml-org/whisper.cpp/issues/3718)**, "abort_callback and encoder_begin_callback do not interrupt mid-computation (mid-transcription)", opened 2026-03-24 by Econ01, closed `NOT_PLANNED` on 2026-09-07 by the stale bot, with no linked PR. A later commenter (Digipom, 2026-09-14) asked to reopen it and nobody answered. Its root cause matches what is below, and its first proposal is the fix this draft would also ask for. So the likely best move is a comment on #3718 (or a new issue that links it, if the maintainer prefers a fresh thread: their call) adding the measured poll gap and the downstream impact.

Also read (found on 2026-12-22 by read-only searches; repeat them before posting):

- [#3888](https://github.com/ggml-org/whisper.cpp/issues/3888) and its fix [PR #4077](https://github.com/ggml-org/whisper.cpp/pull/4077) (merged 2026-09-23): `whisper_full`'s own language detection now passes `abort_callback` through a new `whisper_lang_auto_detect_internal`. That is the pin's line 7014. No open PR for the encoder half turned up (`gh search prs --state open` on "abort_callback", "abort", "cancel"; the only abort-related open PR is #3909, an `addon.node` AbortSignal binding).
- [#3936](https://github.com/ggml-org/whisper.cpp/pull/3936) (merged): `encoder_begin_callback` on the detection path.

## What is true (verified against the v1.9.6 source)

The pin is tag `v1.9.6`, commit `96ec4d9823e9d0211944172da35f9f29134af990` (`core/whisper-sys/engine.pin`). Line numbers are `src/whisper.cpp` of that commit unless noted.

1. `ggml_graph_compute_helper` has two overloads. The one taking a `ggml_cgraph *` (lines 150 to 170) takes an `abort_callback` and installs it with `ggml_backend_set_abort_callback` (lines 159 to 162). The one taking a `ggml_backend_sched_t` (lines 172 to 193) takes no abort callback and never installs one.
2. Every graph computation in `whisper_encode_internal` (conv at line 2451, encoder at 2495, cross at 2511) and in `whisper_decode_internal` (line 3008) goes through the `sched` overload. The overload with the callback is called only at lines 8620 and 8625, in the ggml matmul benchmark, with `nullptr, nullptr`. (The VAD model's graph, line 5330, also uses the `sched` overload.)
3. `whisper_encode_internal` and `whisper_decode_internal` receive `abort_callback` as parameters and use it exactly once each, as their last statement: `return !(abort_callback && abort_callback(abort_callback_data));` (lines 2519 and 3041). The callback is therefore asked after a whole encoder pass or after one decoder step, never during one.
4. ggml's CPU backend can poll per graph node: `ggml/src/ggml-cpu/ggml-cpu.c` lines 3159 to 3162 call `cplan->abort_callback` after each node on thread 0, and `ggml/src/ggml-cpu/ggml-cpu.cpp` lines 186 to 187 copy it from the backend's context, which `ggml_backend_cpu_set_abort_callback` (line 272) sets. Because whisper.cpp never sets it on the backends of the scheduler, that per-node check is dead for `whisper_full`.
5. The header documents the opposite timing: `include/whisper.h` lines 573 to 575, the comment `// called each time before ggml computation starts` above `abort_callback`. The implementation asks after, not before.
6. The public `whisper_lang_auto_detect` / `whisper_lang_auto_detect_with_state` (header lines 378 and 384; source line 4249) call the internal function with `nullptr, nullptr`, so a caller that uses them (the only way to get the probabilities, see the language-probabilities draft) has no abort at all during detection, in addition to the gap above.
7. Master still has the same shape (checked on 2026-12-22 at commit `c331e9ca30b539cb5104150cabd654b6d6cd011c`, 2026-12-11): the `sched` overload is called without a callback at its lines 2453, 2497, 2513 and 3010, and the polls are at 2521 and 3043.

#3718 also asked for a check at the top of the token loop. At the pin that is not needed for decoding: each decoder step ends with the poll (see the reproduction: about one poll per 5 ms during decoding of `base`).

## Reproduction

Needs a ggml model and a 16 kHz mono 16-bit WAV (we used `ggml-base.bin` and an 11 s clip, `jfk.wav`). Build the engine as a static library (no examples) at the pinned commit, then the program below:

```sh
git clone https://github.com/ggml-org/whisper.cpp && cd whisper.cpp && git checkout v1.9.6
cmake -B build -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DWHISPER_BUILD_EXAMPLES=OFF \
      -DWHISPER_BUILD_TESTS=OFF -DGGML_NATIVE=OFF -DGGML_OPENMP=OFF && cmake --build build -j
g++ -O1 -std=c++17 -Iinclude -Iggml/include repro.cpp build/src/libwhisper.a build/ggml/src/libggml.a \
    build/ggml/src/libggml-cpu.a build/ggml/src/libggml-base.a -lpthread -ldl -lm -o repro
./repro ggml-base.bin jfk.wav            # run to completion, logging every abort_callback call
./repro ggml-base.bin jfk.wav abort      # the callback answers true on its first call
```

`repro.cpp` (the `log_cb` and the final `printf` also serve the language-probabilities draft):

```cpp
// Build: see the report. Usage: repro <ggml-model.bin> <16 kHz mono 16-bit wav> [abort-at-first-poll]
#include "whisper.h"
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>

using clk = std::chrono::steady_clock;
static clk::time_point t0;
static double ms() { return std::chrono::duration<double, std::milli>(clk::now() - t0).count(); }

static std::vector<float> read_wav(const char * path) {
    FILE * f = fopen(path, "rb"); if (!f) { perror(path); exit(1); }
    std::vector<unsigned char> b; unsigned char buf[65536]; size_t n;
    while ((n = fread(buf, 1, sizeof buf, f)) > 0) b.insert(b.end(), buf, buf + n);
    fclose(f);
    size_t p = 12;                                   // skip RIFF header, find the "data" chunk
    while (p + 8 <= b.size()) {
        uint32_t sz; memcpy(&sz, &b[p + 4], 4);
        if (!memcmp(&b[p], "data", 4)) {
            std::vector<float> out; const int16_t * s = (const int16_t *) &b[p + 8];
            for (size_t i = 0; i < sz / 2 && p + 8 + 2 * i + 2 <= b.size(); i++) out.push_back(s[i] / 32768.0f);
            return out;
        }
        p += 8 + sz;
    }
    exit(2);
}

static int g_polls = 0; static bool g_abort_first = false;
static bool abort_cb(void *) {
    printf("  abort_callback call #%d at %.0f ms\n", ++g_polls, ms());
    return g_abort_first;                            // true = ask whisper_full to stop
}
static std::string g_log;                            // keep the one log line that carries the probability
static void log_cb(ggml_log_level, const char * text, void *) {
    if (strstr(text, "auto-detected language")) g_log = text;
}

int main(int argc, char ** argv) {
    if (argc < 3) return 1;
    g_abort_first = argc > 3;
    whisper_log_set(log_cb, nullptr);
    whisper_context_params cp = whisper_context_default_params(); cp.use_gpu = false;
    whisper_context * ctx = whisper_init_from_file_with_params(argv[1], cp);
    if (!ctx) return 3;
    std::vector<float> pcm = read_wav(argv[2]);
    printf("audio: %.1f s\n", pcm.size() / 16000.0);

    whisper_full_params p = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
    p.n_threads = 4; p.print_progress = false; p.print_timestamps = false;
    p.language = "auto";                              // auto-detection inside whisper_full
    p.abort_callback = abort_cb;

    t0 = clk::now();
    int rc = whisper_full(ctx, p, pcm.data(), (int) pcm.size());
    printf("whisper_full returned %d after %.0f ms, %d abort_callback calls\n", rc, ms(), g_polls);
    printf("whisper_full_lang_id -> %d (%s); the probability is only in the log line: %s",
           whisper_full_lang_id(ctx), whisper_lang_str(whisper_full_lang_id(ctx)), g_log.c_str());
    whisper_free(ctx);
    return 0;
}
```

Results on 2026-12-22 (Intel Core Ultra 7 155H, 22 logical cores, 4 threads, CPU only, OpenMP off, other processes running; one run each unless noted):

- Run to completion, `language = "auto"`: 33 polls. Call 1 at 681 ms and call 2 at 686 ms are the end of the detection encoder pass and its one-token decode (the detection path is polled since PR #4077). **Call 3, the end of the first transcription encoder pass, comes at 1355 ms: 669 ms after call 2, with no poll in between.** After that the polls are about 5 ms apart (one per decoder step). Three more runs gave the call 2 to call 3 gap as 609 ms, 603 ms and 576 ms.
- Abort at the first poll: `whisper_full` returned `-3` after 588 ms, which is the time of the whole detection pass (mel, encoder, one decoder step) and not of an immediate stop. With a forced language there is no detection pass, so by reading the code (not run here) the first poll is the end of the first transcription encoder pass and the same request is answered one pass later.
- The gap scales with the model. #16's earlier measurement (a spike on a contended machine, n = 2, not re-measured here): the longest poll gap was 1.5 to 1.8 s for `base` and 37 to 45 s for `large-v3-turbo`, with a median gap of 7 to 18 ms ([`docs/planning/prototypes/runtime/README.md`](../planning/prototypes/runtime/README.md)).

## What our code does about it

- The Native core hands its poll to the engine as `params.abort_callback` (`core/whisper-sys/shim/shim.cpp` line 182, through `wsp_shim_full`, lines 244 to 252; `Context::full_abortable` in `core/whisper-core/src/engine.rs`). The poll (`Poller::poll`, `core/whisper-core/src/run.rs` about line 91) answers true when the host's abort hook says so or the Timeout has expired.
- Consequence for users: under the FFI adapter and the Rust crate the Timeout is best effort, with an overshoot of up to one encoder pass (about 0.6 s for `base`, tens of seconds for `large-v3-turbo` on a contended machine); only the process adapter's kill is a hard limit. This is stated in `docs/support-matrix.md` (line 44) and `spec/wire-format.md` (line 75, "What cannot be interrupted today"). A PHP queue worker that gets SIGTERM or hits the job timeout waits for the pass.
- Language pre-detection (`wsp_shim_detect_language`, shim lines 254 to 270, `whisper_lang_auto_detect` at 264) has no abort poll at all; `core/whisper-core/src/model.rs` (about lines 250 to 253) checks the run before and after it.

## Proposed shape

What #3718 proposed and what the maintainer may want to ask about, in prose:

- Give the `sched` overload of `ggml_graph_compute_helper` an abort callback and its user data, and install it on each of the scheduler's backends the way the other overload does (`ggml_backend_set_abort_callback` through `ggml_backend_reg_get_proc_address`, as the existing code for `ggml_backend_set_n_threads` in the same function does), then pass `params.abort_callback` from `whisper_encode_internal` and `whisper_decode_internal`. The CPU backend would then poll per graph node.
- Let the public `whisper_lang_auto_detect*` take the callback, or make `whisper_full` expose the probabilities so callers need not use them (the other draft).
- Open question for upstream, not asserted: how an abort inside a scheduler split behaves on GPU backends and what state the scheduler is left in. **Not tested here:** the agent did not try this change at all, on any backend; the reasoning above is from reading the code.

Offer, only if welcomed and only if the maintainer writes it: a small PR.

## What would let us remove the workaround

The register row's removal condition: the engine polls the abort callback inside the encoder (and detection). Then the core's Timeout under FFI is bounded by a graph node, not a pass; the "best effort" wording in the support matrix, `spec/wire-format.md` and #49's operations docs is revisited (a spec change, so a minor with its own review), and the before-and-after checks around pre-detection go with `wsp_shim_detect_language` once the probabilities are exposed.

## What the agent did not verify

- GPU and Core ML backends (the reproduction is CPU, Linux x86-64).
- That the per-node check in ggml-cpu really fires once `set_abort_callback` is called on the scheduler's CPU backend: read from the source, not run.
- Whether upstream considers the callback's documented meaning ("before ggml computation starts") the intended one.
