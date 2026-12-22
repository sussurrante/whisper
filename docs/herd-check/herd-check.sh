#!/usr/bin/env bash
# The Laravel Herd check (#52): one run on a Mac with Herd, one report file to paste or commit.
# Read docs/herd-check/README.md first. Bash 3.2 compatible (macOS's own).
#
# It runs Herd's PHP, never the PHP on PATH. Read-only apart from: a scratch directory under
# $TMPDIR (the Native core, the model and a temporary copy of the SDK's dependencies; removed at
# the end) and the report. With --core-dir it also fills the tooling cache
# (~/.cache/sussurrante-whisper, or SUSSURRANTE_WHISPER_CACHE_DIR) through `xtask core fetch`.
#
#   herd-check.sh [--core-dir DIR] [--wav FILE] [--model ID] [--out FILE] [--dry-run]
#
# Env (for tests): HERD_CHECK_SDK (the php/ directory to use), HERD_CHECK_ALLOW_NON_DARWIN=1.
# shellcheck disable=SC2329  # functions handed to `capture` are invoked indirectly
set -u

here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)

usage() {
  cat <<'TXT'
usage: herd-check.sh [options]

  --core-dir DIR  Before the first release: a directory holding the macOS build's
                  sussurrante-whisper, libsussurrante_whisper.dylib, xtask and mirror (the CI artefact
                  laravel-core-macos-arm64). Without it the pinned core is installed from its release.
  --wav FILE      The fixture (default: <tooling cache>/fixtures/jfk.wav, which `xtask core fetch` makes).
  --model ID      The registry model to transcribe with (default: base).
  --out FILE      The report (default: ./herd-check-report-<UTC time>.md).
  --dry-run       Print the steps and run nothing.
TXT
}

die() { echo "herd-check: $*" >&2; exit 2; }

dry=0
core_dir=
wav=
model=base
out=
while [ $# -gt 0 ]; do
  case $1 in
    --core-dir) [ $# -ge 2 ] || die "--core-dir needs a value"; core_dir=$2; shift 2 ;;
    --wav) [ $# -ge 2 ] || die "--wav needs a value"; wav=$2; shift 2 ;;
    --model) [ $# -ge 2 ] || die "--model needs a value"; model=$2; shift 2 ;;
    --out) [ $# -ge 2 ] || die "--out needs a value"; out=$2; shift 2 ;;
    --dry-run) dry=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) usage >&2; die "unknown argument '$1'" ;;
  esac
done

[ -n "$out" ] || out=$PWD/herd-check-report-$(date -u +%Y%m%dT%H%M%SZ).md

if [ "$dry" = 0 ] && [ "${HERD_CHECK_ALLOW_NON_DARWIN:-0}" != 1 ] && [ "$(uname -s)" != Darwin ]; then
  die "this check is for a Mac with Herd (uname says $(uname -s)); --dry-run shows the steps anywhere"
fi

# ---- the report ------------------------------------------------------------------------------
work=$(mktemp -d "${TMPDIR:-/tmp}/herd-check.XXXXXX") || die "cannot make a scratch directory"
mirror_pid=
cleanup() {
  [ -n "$mirror_pid" ] && kill "$mirror_pid" 2>/dev/null
  rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 130' INT TERM
raw=$work/report.md
: > "$raw"

say() { printf '%s\n' "$*" >> "$raw"; }
section() { say ""; say "## $1"; say ""; }
last_rc=0
last_out=$work/last.out

# capture DISPLAY CMD [ARG...]: run CMD, record "$ DISPLAY", its output (stdout and stderr) and its
# exit status in the report; never stops the script. A command the host lacks is noted, not run.
capture() {
  local display=$1
  shift
  say '```'
  say "\$ $display"
  if [ "$dry" = 1 ]; then
    say "(dry run: not executed)"
    say '```'
    : > "$last_out"
    last_rc=0
    return 0
  fi
  if ! command -v "$1" >/dev/null 2>&1 && [ ! -x "$1" ]; then
    echo "(not available on this host: $1)" > "$last_out"
    last_rc=127
  else
    "$@" > "$last_out" 2>&1 < /dev/null
    last_rc=$?
  fi
  cat "$last_out" >> "$raw"
  say "[exit $last_rc]"
  say '```'
  return 0
}

# ---- Herd's PHP ------------------------------------------------------------------------------
section "Host"
if [ "$dry" = 1 ]; then
  php="<the output of: herd which-php>"
else
  command -v herd >/dev/null 2>&1 || die "no 'herd' on PATH (Herd's command-line tool; see Herd's settings to install it)"
  php=$(herd which-php 2>/dev/null | tail -n 1)
  [ -n "$php" ] && [ -x "$php" ] || die "'herd which-php' did not name an executable PHP (got '$php')"
fi
say "Herd's PHP: \`$php\`"
say ""

capture "sw_vers" sw_vers
capture "uname -m" uname -m
capture "sysctl -n machdep.cpu.brand_string" sysctl -n machdep.cpu.brand_string
capture "herd --version" herd --version
capture "herd which-php" herd which-php
capture "$php -v" "$php" -v
php_version=unknown
php_old=
if [ "$dry" = 0 ]; then
  php_version=$("$php" -r 'echo PHP_VERSION;' 2>/dev/null)
  "$php" -r 'exit(version_compare(PHP_VERSION, "8.3.0", ">=") ? 0 : 1);' 2>/dev/null || php_old=$php_version
fi
say "PHP_VERSION: \`$php_version\` (the SDK needs 8.3 or newer)"
say ""
capture "$php --ini" "$php" --ini

# ---- the issue's two commands ----------------------------------------------------------------
section "1. How Herd's PHP is signed"
capture "codesign -dvvv --entitlements - \"\$(herd which-php)\"" codesign -dvvv --entitlements - "$php"
sign_out=$work/sign.out
cp "$last_out" "$sign_out"
# The same entitlements as XML, which is easier to read than the default dump.
capture "codesign -d --entitlements :- \"\$(herd which-php)\"" codesign -d --entitlements :- "$php"
cat "$last_out" >> "$sign_out"

section "2. ffi in Herd's PHP (command line)"
php_i_grep() { "$php" -i | grep -i 'ffi'; }
capture "php -i | grep ffi.enable   (all ffi lines are shown)" php_i_grep
php_i_out=$work/phpi.out
cp "$last_out" "$php_i_out"
php_ext_ffi() { "$php" -r 'echo extension_loaded("ffi") ? "ext-ffi: loaded" : "ext-ffi: not loaded", PHP_EOL, "ffi.enable=", var_export(ini_get("ffi.enable"), true), PHP_EOL;'; }
capture "php -r 'extension_loaded(\"ffi\")'" php_ext_ffi
ext_out=$work/ext.out
cp "$last_out" "$ext_out"

# ---- the SDK and the Native core -------------------------------------------------------------
section "3. Install the Native core"
cache=$work/cache
sdk=${HERD_CHECK_SDK:-$repo/php}
install_ok=no
mode=release
[ -n "$core_dir" ] && mode=pre-release
say "Mode: $mode. Scratch cache root: \`$cache\` (removed when the script ends)."
say ""

composer_install() {
  local c
  c=$(command -v composer) || { echo "composer is not on PATH"; return 1; }
  # Herd's PHP runs a phar composer; a composer that is a wrapper script is run directly instead.
  (cd "$work/sdk" && "$php" "$c" install --no-dev --no-interaction --quiet)
  [ -f "$work/sdk/vendor/autoload.php" ] && return 0
  (cd "$work/sdk" && "$c" install --no-dev --no-interaction --quiet)
}
prepare_sdk() {
  if [ -n "$php_old" ]; then
    say "Herd's PHP is $php_old: the SDK needs PHP 8.3 or newer, so nothing was installed or run. Pick a newer PHP in Herd (\`herd isolate\`) and run again."
    return 1
  fi
  if [ "$dry" = 1 ]; then
    capture "composer install --no-dev   (in a temporary copy of php/, unless php/vendor exists)" true
    return 0
  fi
  if [ ! -f "$sdk/vendor/autoload.php" ]; then
    mkdir -p "$work/sdk" && cp -R "$sdk/src" "$sdk/bin" "$sdk/composer.json" "$work/sdk/" || return 1
    [ -d "$sdk/resources" ] && cp -R "$sdk/resources" "$work/sdk/"
    sdk=$work/sdk
    capture "composer install --no-dev   (in a temporary copy of php/)" composer_install
    # A composer that is a wrapper script rather than a phar can exit 0 without installing.
    [ "$last_rc" = 0 ] && [ -f "$work/sdk/vendor/autoload.php" ] || { say "composer did not produce vendor/autoload.php."; return 1; }
  fi
}
if ! prepare_sdk; then
  say "The SDK could not be prepared."
  install_ok="sdk-not-prepared"
  [ -z "$php_old" ] || install_ok="php-too-old: $php_old"
else
  prep_ok=yes
  if [ "$mode" = pre-release ]; then
    if [ "$dry" = 0 ]; then
      for f in sussurrante-whisper xtask mirror; do
        [ -f "$core_dir/$f" ] || die "--core-dir $core_dir has no $f"
      done
      [ -f "$core_dir/libsussurrante_whisper.dylib" ] || [ -f "$core_dir/libsussurrante_whisper.so" ] || die "--core-dir $core_dir has no libsussurrante_whisper.dylib"
      core_dir=$(cd "$core_dir" && pwd)   # xtask runs from the checkout: a relative path would not follow
      chmod +x "$core_dir/sussurrante-whisper" "$core_dir/xtask" "$core_dir/mirror"
    fi
    fetch() {
      if [ "$model" = base ]; then
        (cd "$repo" && "$core_dir/xtask" core fetch)
      else
        (cd "$repo" && "$core_dir/xtask" core fetch --model "$model")
      fi
    }
    capture "xtask core fetch${model:+ [--model $model if not base]}   (clones the engine source, downloads libomp tarballs, the base and silero models, the model asked for and the fixture into the tooling cache; needs git)" fetch
    [ "$last_rc" = 0 ] || prep_ok=no
    devrel() { (cd "$repo" && "$core_dir/xtask" release dev-release --lib-dir "$core_dir" --out "$work/release"); }
    capture "xtask release dev-release   (a scratch release of this build: never published)" devrel
    [ "$last_rc" = 0 ] || prep_ok=no
    pin=$(sed -n 's/^pin=//p' "$last_out" | head -n 1)
    if [ "$dry" = 0 ] && [ "$prep_ok" = yes ]; then
      "$core_dir/mirror" --core-dir "$work/release" > "$work/mirror.log" 2>&1 &
      mirror_pid=$!
      for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25; do
        grep -q '^listening ' "$work/mirror.log" 2>/dev/null && break
        sleep 0.4
      done
      url=$(sed -n 's/^listening //p' "$work/mirror.log" | head -n 1)
      if [ -z "$url" ] || [ -z "$pin" ]; then
        prep_ok=no
        say "The fake mirror or the pin is missing (mirror says: $(head -c 300 "$work/mirror.log" | tr '\n' ' '))."
      else
        say "Fake mirror at $url; pin file \`$pin\` (SUSSURRANTE_WHISPER_TEST_PIN)."
        export SUSSURRANTE_WHISPER_TEST_PIN=$pin
        export SUSSURRANTE_WHISPER_MIRROR=$url
        export HF_ENDPOINT=$url
      fi
    fi
  else
    if [ "$dry" = 0 ] && [ ! -f "$sdk/resources/core-pin.json" ]; then
      say "There is no \`php/resources/core-pin.json\`: no core has been released, so there is nothing to install. Use --core-dir with a CI build."
      prep_ok=no
    fi
  fi
  if [ "$prep_ok" = yes ]; then
    install_cli() { "$php" "$sdk/bin/sussurrante-whisper" install --cache-root="$cache" --model="$model"; }
    capture "sussurrante-whisper install --model=$model   (into the scratch cache root)" install_cli
    [ "$last_rc" = 0 ] && install_ok=yes || install_ok=install-failed
  else
    install_ok=prerequisites-failed
  fi
fi
[ "$dry" = 1 ] && install_ok=dry

if [ "$install_ok" = yes ]; then
  lib=$(find "$cache/core" -name 'libsussurrante_whisper.*' 2>/dev/null | head -n 1)
  cli=$(find "$cache/core" -name 'sussurrante-whisper' 2>/dev/null | head -n 1)
  capture "codesign -dvvv <installed Native core dylib>" codesign -dvvv "$lib"
  cp "$last_out" "$work/lib-sign.out"
  capture "codesign --verify --strict <installed Native core dylib>" codesign --verify --strict --verbose=2 "$lib"
  capture "xattr -l <installed Native core dylib>   (a com.apple.quarantine line would change the result)" xattr -l "$lib"
  capture "xattr -l <installed Native core CLI>" xattr -l "$cli"
elif [ "$dry" = 1 ]; then
  say "(dry run: the Native core dylib's signature and quarantine attributes would be recorded here)"
fi

# ---- transcriptions --------------------------------------------------------------------------
section "4. Transcribe the fixture under each adapter"
[ -n "$wav" ] || wav=${SUSSURRANTE_WHISPER_CACHE_DIR:-$HOME/.cache/sussurrante-whisper}/fixtures/jfk.wav
say "Fixture: \`$wav\`, model \`$model\`. Each adapter runs in its own PHP process, with Herd's own php.ini and no ini overrides."
say ""
res_ffi=-
res_process=-
res_auto=-
no_result=
if [ "$install_ok" = yes ] && [ ! -f "$wav" ]; then
  say "The fixture \`$wav\` does not exist (pass --wav, or run \`cargo xtask core fetch\`)."
  install_ok=no-fixture
fi
for adapter in ffi process auto; do
  if [ "$install_ok" = yes ] || [ "$dry" = 1 ]; then
    probe() { "$php" "$here/probe.php" "$sdk" "$adapter" "$wav" "$model" "$cache"; }
    capture "php docs/herd-check/probe.php <sdk> $adapter <fixture> $model <cache>" probe
    line=$(grep '^RESULT ' "$last_out" | tail -n 1)
    # No RESULT line means the probe itself broke (exit 2, a PHP fatal), which says nothing about Herd.
    [ -n "$line" ] || { line="NORESULT requested=$adapter exit=$last_rc"; no_result="$no_result $adapter(exit $last_rc)"; }
    [ "$dry" = 1 ] && line=-
    case $adapter in ffi) res_ffi=$line ;; process) res_process=$line ;; auto) res_auto=$line ;; esac
  else
    say "- $adapter: not run ($install_ok)."
  fi
done

# ---- summary ---------------------------------------------------------------------------------
field() { printf '%s\n' "$1" | tr ' ' '\n' | sed -n "s/^$2=//p" | head -n 1; }
passed() { [ "$(field "$1" ok)" = yes ] && [ "$(field "$1" match)" = yes ]; }
verdict() { # verdict LINE -> "PASS (used X)" | "FAIL (category)" | "not run"
  case $1 in
    -) echo "not run" ;;
    NORESULT*) echo "no result: the probe itself failed (see its output above)" ;;
    *) if passed "$1"; then echo "PASS (ran under: $(field "$1" used))"; else echo "FAIL ($(field "$1" category); ok=$(field "$1" ok), fixture sentence read=$(field "$1" match))"; fi ;;
  esac
}

# A failure is Herd's to answer for only when the Native core could not be loaded or run at all
# (adapter_unavailable; for the FFI adapter also a PHP Error/FFI exception while loading).
# Anything else (a model, timeout, platform or verification error, wrong text) is not about Herd.
fail_class() { # fail_class LINE ADAPTER -> herd | other:<what>
  local cat
  cat=$(field "$1" category)
  if [ "$(field "$1" ok)" = yes ]; then echo "other:fixture-text-mismatch"; return; fi
  case "$cat" in
    adapter_unavailable) echo herd ;;
    php:Error|php:*FFI*) [ "$2" = ffi ] && echo herd || echo "other:$cat" ;;
    *) echo "other:$cat" ;;
  esac
}

unexpected_failures() {
  local c
  passed "$res_ffi" || { c=$(fail_class "$res_ffi" ffi); case $c in other:*) printf ' ffi: %s;' "${c#other:}" ;; esac; }
  passed "$res_process" || { c=$(fail_class "$res_process" process); case $c in other:*) printf ' process: %s;' "${c#other:}" ;; esac; }
}

hardened=unknown
disable_lv=unknown
if [ "$dry" = 0 ] && [ -s "$sign_out" ]; then
  if grep -Eq 'flags=0x[0-9a-f]+\([^)]*runtime' "$sign_out"; then hardened=yes; else hardened=no; fi
  if grep -q 'com.apple.security.cs.disable-library-validation' "$sign_out"; then disable_lv=yes; else disable_lv=no; fi
fi
ffi_ext=unknown
ffi_enable=unknown
if [ "$dry" = 0 ]; then
  grep -q 'ext-ffi: loaded' "$ext_out" && ffi_ext=yes
  grep -q 'ext-ffi: not loaded' "$ext_out" && ffi_ext=no
  ffi_enable=$(sed -n "s/^ffi.enable=//p" "$ext_out" | head -n 1)
fi

outcome=
if [ "$dry" = 1 ]; then
  outcome="(dry run: nothing was run)"
elif [ "$install_ok" != yes ]; then
  outcome="E: the check could not complete ($install_ok); nothing about Herd is settled"
elif [ -n "$no_result" ]; then
  outcome="E: the check could not complete (the probe produced no result for:$no_result); nothing about Herd is settled"
elif other=$(unexpected_failures); [ -n "$other" ]; then
  outcome="E: a failure that is not about Herd's PHP loading the core (${other%;}); nothing about Herd is settled"
elif passed "$res_ffi" && passed "$res_process"; then
  outcome="A: both adapters work"
elif passed "$res_process"; then
  case "$ffi_enable" in "''"|"'0'"|"'false'"|"'off'"|"'no'") ffi_off=yes ;; *) ffi_off=no ;; esac
  if [ "$ffi_ext" = no ] || [ "$ffi_off" = yes ]; then
    why="observed: ext-ffi loaded=$ffi_ext, ffi.enable=$ffi_enable, so the FFI adapter is switched off here; this is not a signing refusal"
  else
    why="observed: ext-ffi loaded, ffi.enable=$ffi_enable, FFI failed with $(field "$res_ffi" category); see the codesign output for whether Herd's PHP is hardened"
  fi
  outcome="B: the process adapter works, the FFI adapter does not ($why; auto chose: $(field "$res_auto" used))"
elif passed "$res_ffi"; then
  outcome="C: the FFI adapter works, the process adapter does not"
else
  outcome="D: neither adapter works"
fi

section "Summary"
say "| | |"
say "|---|---|"
say "| Herd's PHP | \`$php\` (PHP $php_version) |"
say "| Mode | $mode |"
say "| Hardened runtime on Herd's PHP (advisory) | $hardened |"
say "| disable-library-validation entitlement (advisory) | $disable_lv |"
say "| ext-ffi loaded (CLI) | $ffi_ext |"
say "| ffi.enable (CLI) | ${ffi_enable:-unknown} |"
say "| Core install | $install_ok |"
say "| FFI adapter | $(verdict "$res_ffi") |"
say "| Process adapter | $(verdict "$res_process") |"
say "| auto | $(verdict "$res_auto") |"
say ""
say "**Outcome row: $outcome.** A suggestion from the script's own parsing: the maintainer reads the raw output above and decides (README, \"Outcomes\"). This run covers the command line only: FPM (\`herd\`'s web requests) has its own php.ini and was not exercised."

# ---- publish the report (home directory shortened, so the file can be pasted) -----------------
{
  echo "# Herd check report"
  echo
  echo "Run: $(date -u +%Y-%m-%dT%H:%M:%SZ), repository $(git -C "$repo" rev-parse --short HEAD 2>/dev/null || echo unknown), dry run: $([ "$dry" = 1 ] && echo yes || echo no)."
  cat "$raw"
} | sed "s|$HOME|~|g" > "$out"
echo "report: $out"
echo "outcome: $outcome"
exit 0
