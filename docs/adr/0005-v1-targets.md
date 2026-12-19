---
status: accepted (2026-12-19, ticket 17)
---

# v1 ships three targets: x86-64-v3 and armv8.2-a+dotprod+fp16 on glibc ≥ 2.28, and CPU-only macOS arm64

Goldens are keyed by target, and dropping a target strands its users. So the target list is the hardest-to-reverse part of the build, and v1 keeps it to three, each at one fixed ISA baseline:
- **Linux x86-64 at x86-64-v3** (label; features AVX, AVX2, FMA, F16C, BMI2);
- **Linux arm64 at `armv8.2-a+dotprod+fp16`**;
- **macOS arm64, CPU-only.**

The spike measured no speed loss for the static v3 baseline against a native build. Lower baselines are slower, and their quantized output drifts (ticket 08). Adding a lower target later is additive, while removing one would break users. Linux builds run in `manylinux_2_28`, which sets a glibc floor of 2.28, with libstdc++ linked statically (`libgcc_s` stays dynamic, because Rust std needs it). macOS builds with Accelerate off and a deployment target of 11.0.

## Considered options

- **x86-64-v2, alone or as a second x86-64 target:** reaches pre-Haswell CPUs, low-end Atom/Celeron and VMs with a generic CPU model (Proxmox's default `x86-64-v2-AES`), but it's slower and doubles builds and goldens. It's deferred until there's demand.
- **Plain `armv8-a` (NEON only):** would include Raspberry Pi 4/3 and Graviton 1, at the cost of speed and a different set of goldens.
- **Upstream's Ubuntu 22.04 build (glibc ≥ 2.34/2.35):** excludes RHEL 8, Debian 11 and Ubuntu 20.04, with no compensating benefit.
- **macOS with Accelerate:** faster BLAS, but Accelerate is a system library that changes with macOS updates. The same binary could then produce different bytes on different macOS versions, which breaks "byte-identical within a target".
- **Dynamic libstdc++:** ties the floor to the system `GLIBCXX` version, and can meet another libstdc++ already loaded into PHP (intl/ICU, imagick).

## Consequences

- Before loading or exec'ing the Native core, each language package resolves the target from OS, architecture, libc and CPU features, in code not compiled at the baseline. A host with no target, or a CPU below the baseline, gets a typed error (provisionally `platform_unsupported` / `cpu_unsupported`) instead of a loader failure or SIGILL. The Native core and CLI check again on their own. Neither error makes `auto` fall back to the process adapter.
- **Each target's ISA baseline is an explicit list of features; "x86-64-v3" is only a label.**
  - x86-64: AVX, AVX2, FMA, F16C, BMI2, as the spike built it, *not* `-march=x86-64-v3`, which would also allow BMI1, LZCNT and MOVBE and could move the goldens.
  - arm64: `armv8.2-a+dotprod+fp16`, checked through the Linux hwcaps (`asimddp`, `fphp`/`asimdhp`; confirm the names when building).
  - That single list drives the compiler flags, the PHP check on `/proc/cpuinfo`, the Rust self-check and the kernel path that `wsp_info` reports.
  - Only ggml is compiled at the baseline. The Rust crates are built without a raised `target-cpu`, because the self-check runs in them, and libomp is built at the default ISA, because its constructors run at `dlopen`.
- The static build contains no AVX-512 code, so AVX-512 hosts produce the same output as AVX2 hosts.
- CI enforces the Linux floor by symbol versions (max `GLIBC_` ≤ 2.28, and NEEDED holds only the libc family plus `libgcc_s`, which Rust std requires). A smoke test runs the bare CLI in `almalinux:8`.
- macOS binaries are stripped, then ad-hoc re-signed. There's no Developer ID signing or notarisation: Composer and curl downloads aren't quarantined, and Developer ID signing wouldn't satisfy a hardened host's library validation anyway.
- Excluded and listed as unsupported: Raspberry Pi 4/3, Graviton 1, pre-AVX2 x86, musl/Alpine, Windows, Intel Macs.
