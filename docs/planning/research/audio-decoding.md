# Audio decoding and resampling without ffmpeg

Sources: throwaway shallow clones (HEAD as of 2026-12-18, not kept) of ggml-org/whisper.cpp (c331e9c, 2026-12-11), mackron/dr_libs, mackron/miniaudio (tag 0.11.26 line), pdeljanov/Symphonia (0.6.1), HEnquist/rubato (v5.1.1), hajimehoshi/go-mp3, mewkiz/flac, lieff/minimp3, libsndfile/libsamplerate, `gh api` metadata; Via LA, ffmpeg.org legal page, pkg.go.dev search. Nothing was executed or built. Paths `X:line` refer to each upstream repo at its 2026-12-18 HEAD (or the tag given). "Inference" marks my own reasoning.

## Bottom line

- **The floor (WAV/PCM/MP3/FLAC) is cheap to reach with no ffmpeg.** dr_libs (`dr_wav`, `dr_mp3`, `dr_flac`) are single-file C, dual-licensed Unlicense/MIT-0 (`dr_libs/LICENSE:1-8`; miniaudio `LICENSE` same). miniaudio bundles them as built-in WAV/FLAC/MP3 decoders (`miniaudio/README.md:36`; `miniaudio.h:636-640`). Symphonia (pure Rust, MPL-2.0) does all four too.
- **whisper.cpp's decoding is not in the library.** `libwhisper` takes `float*` 16 kHz mono PCM (`whisper.h:58`, `whisper_full(ctx, wparams, samples, n)`; `whisper.h:280,607`). Decoding is in `examples/common-whisper.cpp`, via a **vendored miniaudio 0.11.24** (`examples/miniaudio.h:3748-3750`) with `stb_vorbis` for OGG Vorbis (`common-whisper.cpp:8-9`), `MA_NO_DEVICE_IO` etc. (`:20-26`). ffmpeg is only an optional fallback (`WHISPER_COMMON_FFMPEG`, links libav* via CMake, `examples/CMakeLists.txt:23-44`). The SDK must therefore supply its own decode step; there is no upstream API to wrap. whisper.cpp's CLI README lists "flac, mp3, ogg, wav" (`examples/cli/README.md:10`); no M4A/AAC/Opus.
- **Resampling quality is a real catch with miniaudio.** whisper.cpp asks miniaudio to convert straight to 16 kHz f32 mono (`ma_decoder_config_init(ma_format_f32, 1, WHISPER_SAMPLE_RATE)`, `common-whisper.cpp:~83`), and miniaudio's only built-in resampler is **linear interpolation plus a 4th-order low-pass** ("fastest, lowest quality", `miniaudio.h:2963,3001-3007,12259-12263`). It is what upstream ships and people transcribe with, but a sinc resampler is better engineering. Whether the accuracy (WER) difference matters is **not measured here**; it needs a spike if it's contested.
- **M4A/AAC-LC can be raised into the floor, but only in some languages.** Rust: Symphonia `aac` + `isomp4` features, AAC-LC status "Great", MP4 "Great", HE-AAC not implemented (`Symphonia/README.md:~75-110`; `symphonia/Cargo.toml:21-24`: aac is non-default). Go: pure-Go options exist but are all new (created 2026-07 to 2026-11): `tphakala/go-aac` (LGPL-2.1, AAC-LC only, 9 stars) + `tphakala/go-m4a` (MIT); `gen2brain/aac` (MIT, ADTS only, 1 star). C/PHP-FFI core: miniaudio has **no** AAC/M4A; options are fdk-aac (non-free-ish licence) or faad2 (GPL) — i.e. nothing permissive in C that I could verify. (Inference: a shared native core in C/C++ cannot cheaply carry M4A; a Rust core with Symphonia could.)
- **AAC patents are not a settled "free" matter.** Via LA still runs a live AAC pool, covering AAC-LC, HE-AAC etc., with per-unit fees for sold encoders/decoders and a "components or implementations are not covered" clause; the page says nothing on expiry or on free/open-source exemptions (https://www.via-la.com/licensing-2/aac/). Contrast MP3: patents expired (US 2017; most countries 2012) per Wikipedia (secondary source; https://en.wikipedia.org/wiki/MP3). Inference: shipping AAC decoding in an MIT package is a legal-risk decision for the maintainer, not a technical one; the ffmpeg-on-PATH path pushes that risk onto the user's own install.
- **Neither decode nor resample needs to be streaming for 1 h audio, but whisper.cpp itself wants a whole buffer.** 1 h × 16 000 Hz × 4 B = **230.4 MB** (mono f32); 115 MB as i16. `common-whisper.cpp` reads the entire file into one `std::vector<float>` (`:~14-35`), after `ma_decoder_get_length_in_pcm_frames`, which for MP3 **decodes the whole file** just to count frames (`miniaudio.h:10095-10102`, `96571-96593`; fast path only if a Xing/Info header gives the count) and returns 0 for Vorbis. All decoders compared are chunk-capable (miniaudio `ma_decoder_read_pcm_frames`, Symphonia packet loop, go-mp3/flac readers), so chunked decode→resample→feed is possible; whether whisper's `whisper_full` can take chunks without context loss is an engine-side question for the runtime ticket.
- **ffmpeg licensing: invoking is far cheaper than linking.** FFmpeg is LGPL-2.1+, GPL if GPL parts are enabled; an LGPL build needs no `--enable-gpl/--enable-nonfree`, dynamic linking, and a source-offer/notice checklist (https://ffmpeg.org/legal.html). Spawning a user-installed `ffmpeg` binary puts none of that on the SDK (inference; the page speaks only of distributing/linking). It also leaves AAC patent exposure with the user's installation.
- **Single shared decoder vs per language** is an open design call; evidence in the table below. Nothing found makes a *per-language pure decoder* impossible for the floor; Go's MP3 story (go-mp3 archived) is the weakest per-language link.

## 1. How whisper.cpp itself decodes

- `examples/common-whisper.cpp`: `read_audio_data(fname, pcmf32, pcmf32s, stereo)` builds a miniaudio decoder configured f32, 1 or 2 channels, 16 kHz (`WHISPER_SAMPLE_RATE`), tries `ma_decoder_init_file`, then, only if built with `WHISPER_COMMON_FFMPEG`, calls `ffmpeg_decode_audio()` (from `examples/ffmpeg-transcode.cpp`) to produce WAV in memory and decodes that with miniaudio (`:~100-150`). There's also a memory-buffer overload (`:~160-175`) used by server-style callers, and stdin ("-") support.
- Vendored: `examples/miniaudio.h` (0.11.24, 95 844 lines) and `examples/stb_vorbis.c` (public domain, v1.22). The upstream miniaudio clone is newer (0.11.26 tag, last push 2026-10-31).
- Scope: these are *examples*; `libwhisper`'s public header has no decoding API. The Go binding's own deps pull `go-audio/wav` for examples (`bindings/go/go.mod:6`) — that repo is archived (Apache-2.0, last push 2024-10-28). whisper-rs examples use `hound` (WAV only) (`whisper-rs/Cargo.toml:23`, `examples/audio_transcription.rs`).

## 2. Candidate libraries

| Candidate | Formats | Licence | Maturity / state (2026-12-18) | Same native artefact as whisper.cpp? |
|---|---|---|---|---|
| dr_wav / dr_mp3 / dr_flac (mackron/dr_libs) | WAV (PCM, float, ADPCM, a/mu-law), MP3 (minimp3-based, `dr_libs/README.md`), FLAC | Unlicense or MIT-0 | actively maintained; last push 2026-11-26; dr_mp3 header says v0.7.5 "UNRELEASED" | yes: single-file C |
| miniaudio | built-in WAV/FLAC/MP3 (it embeds dr_libs), Vorbis via stb_vorbis in whisper.cpp, custom backends (libopus/libvorbis examples in `extras/decoders`) | Unlicense or MIT-0 | very active; push 2026-11-24 | yes, whisper.cpp does exactly this (`MA_NO_DEVICE_IO` etc.). Resampler is linear only |
| minimp3 (lieff) | MP3 | CC0-1.0 | push 2026-12-18 (active) | yes |
| Symphonia (Rust) | AAC-LC, ALAC, MP1-3, FLAC, Vorbis, WAV/PCM, ADPCM; containers MP4, MKV/WebM, OGG, CAF, AIFF; Opus "-" in table, libopus adapter crate exists | MPL-2.0 (file-level copyleft) | 0.6.1 released 2026-08-13; ~3.5k stars; README claims Excellent for MP3/FLAC/WAV/Vorbis, Great for AAC-LC | yes only if the core is Rust (or as a Rust staticlib exporting a C ABI; inference). Not a C API today: "planned features: C API" (README) |
| Go `hajimehoshi/go-mp3` | MP3 | Apache-2.0 | **archived**, README "no longer maintained", last push 2023-04-02 | n/a (Go) |
| Go `mewkiz/flac` | FLAC | Unlicense | active; v1.0.14 2026-08-19, hardening vs corrupt files | n/a |
| Go WAV: `go-audio/wav` (archived 2024), `youpy/go-wav` (ISC, active 2026-12) | WAV | Apache-2.0 / ISC | — | n/a |
| Go AAC: `tphakala/go-aac` + `go-m4a` | AAC-LC, M4A (also Opus/FLAC in M4A) | LGPL-2.1 (aac), MIT (m4a) | created July 2026, 9 and 4 stars; claims bit-exact vs ffmpeg `aac_fixed` (README) | n/a; cgo-free |
| Go AAC: `gen2brain/aac` | AAC ADTS | MIT | created 2026-11, 1 star | n/a |
| Go AAC: `llehouerou/go-faad2` | M4A via FAAD2 compiled to WASM | GPL-2.0 | 0 stars | n/a; GPL is incompatible with an MIT distribution (inference) |
| libsndfile | WAV, FLAC, OGG, Opus, and others; **no MP3** historically (MP3 added in 1.1) — not verified here | LGPL-2.1 | active (push 2026-12-13) | dynamic link only for an MIT package; an extra shared lib; not needed given dr_libs |

Not verified (flagged): libsndfile's MP3 support details; fdk-aac / faad2 licence texts (only GitHub's NOASSERTION/GPL labels were seen).

## 3. Resamplers

- **miniaudio**: linear + LPF only (`miniaudio.h:2955-3010`); a custom algorithm hook exists (`ma_resample_algorithm_custom`). Built into whisper.cpp already.
- **libsamplerate** (libsndfile org): BSD-2-Clause (`libsamplerate/COPYING:1`), sinc converters; last push 2026-08-13. Plain C, embeddable.
- **speexdsp** (xiph): resampler is BSD-licensed; GitHub reports NOASSERTION; active (2026-12-01). Not read in detail.
- **soxr**: `chirlu/soxr` mirror last pushed 2023-11-14; licence LGPL-2.1+ (not verified from source here) → awkward for an MIT package.
- **rubato** (Rust): MIT OR Apache-2.0 (`rubato/Cargo.toml:7`), v5.1.1 (2026-12-10), async sinc and fast FFT synchronous resamplers, chunked processing (`rubato/README.md`). A 44.1/48 kHz → 16 kHz ratio is a fixed rational (160/147 and 3/1 style), which is the "synchronous" FFT case (README, "Synchronous resampling").
- Go: I found no maintained pure-Go sinc resampler in the time spent; not verified. (Open.)
- Performance: nothing measured here. For scale: Symphonia's own benchmark (Feb 2023, https://github.com/pdeljanov/Symphonia/blob/main/BENCHMARKS.md) decodes a few-minute 44 kHz MP3/FLAC/AAC clip in ~130-960 ms depending on CPU, within roughly 0.5-1.3× ffmpeg's decoder. (Inference: decode of an hour is seconds, versus minutes of whisper inference on CPU; resample adds comparable-or-less. Needs a measured spike.)

## 4. M4A/AAC: what it would take

- Rust path: add features `aac`, `isomp4` on the `symphonia` crate; AAC-LC only (no SBR/PS, so HE-AAC files — common for low-bitrate voice recordings — would fail; the feature entries are "-" in the README table). Phone/voice-memo M4A is usually AAC-LC (inference; not verified for iOS Voice Memos).
- Go path: go-aac + go-m4a, new and low-star, LGPL-2.1 on the codec (LGPL ok for a Go module? static linking in Go is the standard hazard; inference, needs legal read).
- C/native core path: no permissive AAC decoder identified. Would otherwise embed a Rust staticlib (Symphonia) or FAAD2/fdk.
- Patent angle: see bottom line. The Via LA page does not say whether the AAC-LC patents have expired; I did not find a primary source stating they have.

## 5. Optional ffmpeg path

- Invoke: spawn `ffmpeg -i in -ar 16000 -ac 1 -f f32le -` (or s16le) and stream stdout; this is what whisper.cpp's README recommends for pre-conversion (`README.md:103-106`, 16-bit WAV). Detect via PATH. No linking, no licence entanglement beyond the user's own install. Streams, so memory is bounded by the consumer.
- Link libav*: whisper.cpp does this under a CMake flag (`examples/CMakeLists.txt:23-44`, `README.md:538-556`). For an MIT package it brings the LGPL checklist from ffmpeg.org/legal (dynamic linking, source for the exact binary, notices) and ties a prebuilt native artefact to a specific libav ABI. Inference: poor fit for "no manual build".

## 6. Long audio and memory

- 1 h, 16 kHz, mono: f32 = 230.4 MB; i16 = 115.2 MB. 4 h f32 ≈ 0.92 GB. (arithmetic)
- Intermediate decode: miniaudio decodes and converts frame-by-frame inside `ma_decoder_read_pcm_frames` (data-source pipeline), so source-rate PCM for the whole file need not be held. The whisper.cpp example does hold one full 16 kHz buffer.
- MP3 duration pre-count decodes the full file unless a Xing/Info frame is present (`miniaudio.h:96571-96593`). A chunked reader should not pre-count.
- Engine side: `whisper_full` consumes the full sample array (`whisper.h:607`). Chunked transcription across windows is an SDK-level concern (VAD/segmentation), outside this ticket.

## 7. Where should decoding live — evidence only

| Option | Evidence for | Evidence against |
|---|---|---|
| Shared native piece in the same artefact as whisper.cpp (C: miniaudio/dr_libs) | proven by whisper.cpp itself; one behaviour for PHP/Go/Rust; Unlicense/MIT-0; PHP gets decoding through the same FFI lib with no PHP-side code | M4A/AAC out of reach in C without GPL/non-free libs; linear resampler quality; crash in a decoder takes down the host process (PHP-FFI worker) |
| Shared native piece, Rust core (Symphonia + rubato) | AAC-LC/M4A/OGG Vorbis in a "memory-safe" decoder (100% safe Rust, README); MPL-2.0 file-level only; good resampler | pulls Rust toolchain into the native artefact build; Symphonia has no C API yet; Opus not done; HE-AAC absent |
| Per-language decoders | Rust: Symphonia+rubato; Go: mewkiz/flac + (MP3 gap) | Go MP3 lib archived; Go AAC libs weeks old; PHP has no credible pure decoder (none evaluated) so PHP needs the native piece anyway; behaviour differences across languages complicate the conformance suite |
| ffmpeg subprocess only | zero licence burden; widest formats | violates "zero-setup floor" |

## Open / unconfirmed

- WER impact of miniaudio's linear resampler vs sinc: no source found; needs a measurement spike.
- Real decode+resample throughput of dr_libs/miniaudio vs Symphonia+rubato on a 1 h file (no benchmark executed).
- AAC patent expiry/enforcement status for AAC-LC: Via LA page silent; no primary statement found.
- MP3 patent expiry cited from Wikipedia only (secondary); primary (Fraunhofer/Technicolor announcement) not fetched.
- How `ma_decoder_get_length_in_pcm_frames` returning 0 for Vorbis behaves in whisper.cpp's `read_audio_from_decoder` (may read zero frames for OGG; not tested).
- Symphonia Opus decoder status ("-" in README) and the `symphonia-adapter-libopus` crate's licence/maturity; Opus-in-OGG (WhatsApp/Telegram voice notes) is thus unconfirmed everywhere except via ffmpeg.
- libsndfile MP3 support, soxr licence text, speexdsp resampler licence, FAAD2/fdk-aac licence terms: not read at source.
- Go sinc resampler options not surveyed.
