# Herd check (#52)

One manual run on a Mac with Laravel Herd settles (or honestly leaves open) the **support tier** of Herd in the [support matrix](../support-matrix.md). The agent-doable part is this directory; the run is the maintainer's, because Herd cannot run in CI. Nothing here changes a tier by itself.

**The question.** Herd's `php` is a static binary. If it is signed with the hardened runtime and library validation, macOS refuses to load an ad-hoc-signed Native core dylib into it, and the **FFI adapter** fails (`adapter_unavailable`; `auto` then falls back to the **process adapter**, which runs the CLI and is not affected). If `ffi.enable` is `false`, the FFI adapter is off for the same reason as on any PHP. Nobody has looked ([#17](https://github.com/sussurrante/whisper/issues/17), item 7): no primary source says how Herd signs its PHP, and the OpenMP/native-core spike never tested it.

## Run it

You need: the Mac with Herd, `herd` on `PATH`, a checkout of this repository (`main`), `composer`, `curl`, `git`. About 10 minutes, most of it downloads.

**Before the first release** (core 0.0.0 has no release, so no pin file and nothing to install from GitHub): use the CI build of the Native core for macOS.

```sh
gh run list -R sussurrante/whisper --workflow laravel.yml --branch main --status success --limit 1   # newest run id
gh run download <run-id> -R sussurrante/whisper -n laravel-core-macos-arm64 -D /tmp/laravel-core      # artefacts last 3 days: re-run the workflow if gone
docs/herd-check/herd-check.sh --core-dir /tmp/laravel-core
```

(`gh` does not quarantine what it downloads. If you fetched the zip in a browser, run `xattr -dr com.apple.quarantine /tmp/laravel-core` first; the report records the quarantine attribute of the installed core either way, because it would change the result.) This is a dev build, ad-hoc signed by the linker; the release pipeline strips and re-signs ad hoc (`codesign -s - -f`). Neither has a team ID, so library validation sees the same thing, but once a release exists, repeat the run the second way and say so in the issue.

**After a release** (a checkout whose `php/resources/core-pin.json` exists): `docs/herd-check/herd-check.sh`. It installs the pinned core from the release.

Options: `--wav FILE` (default `~/.cache/sussurrante-whisper/fixtures/jfk.wav`, which `xtask core fetch` makes), `--model ID` (default `base`), `--out FILE` (default `./herd-check-report-<time>.md`), `--dry-run` (prints every step, runs nothing, works on any OS).

What it does, in order, with Herd's PHP (`herd which-php`, never the `php` on `PATH`):

1. records the host (`sw_vers`, CPU, Herd and PHP versions, the loaded `php.ini`);
2. `codesign -dvvv --entitlements - "$(herd which-php)"` (plus the entitlements as XML);
3. `php -i | grep ffi` and `extension_loaded('ffi')`;
4. installs the Native core and the model into a scratch cache root under `$TMPDIR` (removed at the end), then records `codesign`/`xattr` of the installed dylib and CLI;
5. transcribes the `jfk.wav` fixture through `docs/herd-check/probe.php` under `ffi`, `process` and `auto`, each in its own PHP process with Herd's own `php.ini` and no overrides; a pass needs the transcription to contain "ask not what your country can do for you";
6. writes one Markdown report with every command, its output and exit status, and a **Summary** with a suggested outcome letter (A to E below). The suggestion is the script's parse; read the raw output before relying on it.

It writes nothing outside the scratch directory and the report (before the first release it also fills the tooling cache, `~/.cache/sussurrante-whisper`, through `xtask core fetch`, as CI does). The home directory is shortened to `~` in the report, so the file can be pasted into the issue or committed. Exit status 0 means a report was written, whatever it says; 2 means a precondition failed (not a Mac, no `herd`, a bad `--core-dir`).

**Scope of the answer.** This is the command line: queue workers and Artisan, the primary place to run inference. FPM (Herd's web requests) has its own `php.ini`; the report says it was not exercised. To see FPM's `ffi.enable`, serve `<?php var_dump(extension_loaded('ffi'), ini_get('ffi.enable'));` from a Herd site. Run once per PHP version you care about (`herd which-php` follows the directory's version; `herd isolate`).

## Outcomes and the matrix row

Today's row ([`support-matrix.md`](../support-matrix.md), "Environment and adapter"):

```
| Laravel Herd | presumably ✅ | ✅ | Unverified (not yet run on a Mac with Herd: [check](herd-check/README.md)) |
```

Replace it by the case the report shows. `<…>` comes from the report (Herd and PHP versions, macOS, date, `codesign` flags).

**A. Both adapters pass.** Herd's PHP loads the Native core.

```
| Laravel Herd (CLI) | ✅ default under `auto` | ✅ | Unverified: ran by hand on Herd <v> (PHP <v>, macOS <v>, <date>); CI cannot run Herd |
```

*A tier decision to make.* The glossary defines **supported** as "built and checked by CI on every release", and Herd cannot be run in CI, so a manual run fits **unverified** (the row now says what was seen, which is more than "presumably"). #52's Done-when allows "supported", but that needs the maintainer to widen the definition of **support tier** in `CONTEXT.md` (and say so in an ADR amendment or the matrix intro) to admit a manual check, with a date and a version. Do not mark it supported without that.

If the maintainer accepts a dated manual check as meeting the definition, the row is instead:

```
| Laravel Herd (CLI) | ✅ default under `auto` | ✅ | Supported (checked by hand on Herd <v>, PHP <v>, macOS <v>, <date>; re-checked at each core minor) |
```

and the glossary change goes in the same commit.

**B. FFI fails, process passes** (the report's FFI row shows the category and message, typically `adapter_unavailable`; `auto` chose `process`).

```
| Laravel Herd (CLI) | ❌ (Herd's PHP refuses the Native core: <category>, <flags from codesign>) | ✅ default under `auto` | Unverified: ran by hand on Herd <v> (PHP <v>, macOS <v>, <date>); CI cannot run Herd |
```

Add a sentence under the table: on Herd, queue workers run through the process adapter (timeout is a hard kill there), and the FFI adapter needs a PHP that is not hardened. If the cause is `ffi.enable=false` or `ext-ffi` missing, say so instead, with the `php.ini` line that turns it on (that is a user setting, not a refusal). If you want a workaround, it needs a row in [`upstream.md`](../upstream.md) (hard rule 7).

**C. FFI passes, process fails.** Unexpected: read the failing category (a quarantined or non-executable CLI is the likely cause; the report shows the `xattr` lines).

```
| Laravel Herd (CLI) | ✅ | ❌ (<category>) | Unverified: ran by hand on <…>; <what failed> |
```

**D. Neither works.**

```
| Laravel Herd | ❌ (<why>) | ❌ (<why>) | Unsupported: <one line>, seen on Herd <v>, PHP <v>, macOS <v>, <date> |
```

**E. The run could not complete** (the install failed, no fixture, no Mac access): the row stays unverified, with the reason.

```
| Laravel Herd | presumably ✅ | ✅ | Unverified (<reason: e.g. the install failed with core_verification_failed on <date>; see #52>) |
```

In every case, post or commit the report (`docs/measurements/52/` is the place that matches the repository's other manual runs), tick the Done-when box yourself, and close #52.

## Testing the script

`docs/herd-check/test.sh` (CI job `herd-check`) runs the script against fake `herd`, `codesign`, PHP, `xtask` and mirror on any host: every outcome letter, the pre-release path (`xtask core fetch`, `dev-release`, the mirror, the pin and mirror reaching the install), the dry run calling nothing, the refusals, home-directory redaction and the scratch cleanup; and `probe.php` against the real SDK's failure path. It cannot say how Herd behaves: it checks that the report records what Herd does faithfully.
