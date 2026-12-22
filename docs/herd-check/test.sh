#!/usr/bin/env bash
# Tests for herd-check.sh (#52) on any host, with fake `herd`, `codesign`, PHP, xtask and mirror, plus
# the real probe.php against the real SDK for its failure path. Nothing here can say how Herd behaves:
# that is what the maintainer's run on a Mac is for.
#
#   docs/herd-check/test.sh          (PHP=/usr/bin/php to name a php with ext-json; default: php)
set -u

here=$(cd "$(dirname "$0")" && pwd)
script=$here/herd-check.sh
repo=$(cd "$here/../.." && pwd)
php_bin=${PHP:-php}
t=$(mktemp -d "${TMPDIR:-/tmp}/herd-check-test.XXXXXX")
trap 'rm -rf "$t"' EXIT

failed=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; failed=$((failed + 1)); }
has() { grep -Eq -- "$2" "$1" && ok "$3" || { bad "$3 (no match for: $2)"; sed 's/^/     | /' "$1" | head -40; }; }
lacks() { grep -Eq -- "$2" "$1" && { bad "$3 (found: $2)"; } || ok "$3"; }

# ---- fakes -----------------------------------------------------------------------------------
real_home=$HOME
export HOME=$t/home
mkdir -p "$HOME" "$t/bin" "$t/sdk/bin" "$t/sdk/vendor" "$t/sdk/resources" "$t/core"
export CALLS=$t/calls.log
: > "$CALLS"
echo '<?php' > "$t/sdk/vendor/autoload.php"
echo '{}' > "$t/sdk/resources/core-pin.json"
echo 'fake wav' > "$t/jfk.wav"
export HERD_CHECK_SDK=$t/sdk

cat > "$t/bin/herd" <<SH
#!/bin/sh
echo "herd \$*" >> "\$CALLS"
case \$1 in
  which-php) echo "$HOME/Library/Application Support/Herd/bin/php84" ;;
  --version) echo "Herd 1.99 (fake)" ;;
esac
SH
cat > "$t/bin/codesign" <<'SH'
#!/bin/sh
echo "codesign $*" >> "$CALLS"
case "$*" in
  *entitlements*:-*) [ "$CODESIGN_MODE" = hardened-ok ] && echo '<key>com.apple.security.cs.disable-library-validation</key><true/>' ;;
  *entitlements*) echo "CodeDirectory v=20500 flags=$( [ "$CODESIGN_MODE" = adhoc ] && echo '0x2(adhoc)' || echo '0x10000(runtime)')" >&2
                  [ "$CODESIGN_MODE" = hardened-ok ] && echo 'com.apple.security.cs.disable-library-validation' ;;
  *) echo "Signature=adhoc" >&2 ;;
esac
SH
mkdir -p "$HOME/Library/Application Support/Herd/bin"
cat > "$HOME/Library/Application Support/Herd/bin/php84" <<'SH'
#!/bin/sh
echo "php $*" >> "$CALLS"
case $1 in
  -v) echo "PHP 8.4.1 (cli) (fake)" ;;
  --ini) echo "Loaded Configuration File: $HOME/Library/Application Support/Herd/config/php/84/php.ini" ;;
  -i) printf 'ffi\nFFI support => enabled\nffi.enable => preload => preload\n' ;;
  -r)
    case $2 in
      *version_compare*) [ -z "$FAKE_OLD" ] || exit 1; exit 0 ;;
      'echo PHP_VERSION;') printf '%s' "${FAKE_OLD:-8.4.1}" ;;
      *) if [ "$FAKE_FFI_OFF" = 1 ]; then printf 'ext-ffi: not loaded\nffi.enable=%s\n' "'0'"; else printf 'ext-ffi: loaded\nffi.enable=%s\n' "'preload'"; fi ;;
    esac ;;
  *probe.php)
    adapter=$3
    eval "mode=\${FAKE_$(echo "$adapter" | tr a-z A-Z):-pass}"
    used=$adapter
    [ "$adapter" = auto ] && used=${FAKE_AUTO_USED:-ffi}
    if [ "$mode" = broken ]; then
      echo "PHP Fatal error: fake" >&2
      exit 2
    fi
    if [ "$mode" = pass ]; then
      echo "{\"requested\":\"$adapter\",\"ok\":true}"
      echo "RESULT requested=$adapter used=$used ok=yes match=yes category=-"
    else
      echo "{\"requested\":\"$adapter\",\"ok\":false}"
      eval "cat=\${FAKE_$(echo "$adapter" | tr a-z A-Z)_CAT:-adapter_unavailable}"
      if [ "$mode" = mismatch ]; then echo "RESULT requested=$adapter used=$adapter ok=yes match=no category=-"; exit 1; fi
      echo "RESULT requested=$adapter used=- ok=no match=no category=$cat"
      exit 1
    fi ;;
  *sussurrante-whisper)
    echo "install pin=${SUSSURRANTE_WHISPER_TEST_PIN:-none} mirror=${SUSSURRANTE_WHISPER_MIRROR:-none} args=$*" >> "$CALLS"
    [ "${FAKE_INSTALL:-pass}" = pass ] || { echo "core_verification_failed: fake" >&2; exit 1; }
    for a in "$@"; do case $a in --cache-root=*) root=${a#--cache-root=} ;; esac; done
    mkdir -p "$root/core/0.0.0/macos-arm64"
    echo lib > "$root/core/0.0.0/macos-arm64/libsussurrante_whisper.dylib"
    echo cli > "$root/core/0.0.0/macos-arm64/sussurrante-whisper"
    echo "Native core 0.0.0 for macos-arm64: installed" ;;
esac
SH
chmod +x "$t/bin/herd" "$t/bin/codesign" "$HOME/Library/Application Support/Herd/bin/php84"

# a CI artefact stand-in for --core-dir
cat > "$t/core/xtask" <<'SH'
#!/bin/sh
echo "xtask $* cwd=$(pwd)" >> "$CALLS"
[ -f spec/registry.json ] || { echo "no spec/registry.json above the current directory" >&2; exit 1; }
if [ "$1 $2" = "release dev-release" ]; then
  while [ $# -gt 0 ]; do [ "$1" = --out ] && out=$2; shift; done
  mkdir -p "$out"; echo "pin=$out/core-pin.json"
fi
SH
cat > "$t/core/mirror" <<'SH'
#!/bin/sh
echo "mirror $*" >> "$CALLS"
echo "listening http://127.0.0.1:9"
exec sleep 60
SH
echo cli > "$t/core/sussurrante-whisper"; echo lib > "$t/core/libsussurrante_whisper.dylib"
chmod +x "$t/core/xtask" "$t/core/mirror"

export PATH=$t/bin:$PATH
export HERD_CHECK_ALLOW_NON_DARWIN=1
export CODESIGN_MODE=hardened
run() { # run NAME [args]: writes $t/NAME.md and $t/NAME.out
  local name=$1
  shift
  : > "$CALLS"
  bash "$script" --wav "$t/jfk.wav" --out "$t/$name.md" "$@" > "$t/$name.out" 2>&1
  echo $? > "$t/$name.rc"
}

# ---- scenarios -------------------------------------------------------------------------------
echo "== a run where both adapters work"
CODESIGN_MODE=hardened-ok run all
has "$t/all.md" 'Outcome row: A: both adapters work' "outcome A"
has "$t/all.md" 'disable-library-validation entitlement \(advisory\) \| yes' "entitlement detected"
has "$t/all.md" 'Hardened runtime on Herd.s PHP \(advisory\) \| yes' "hardened runtime detected"
has "$t/all.md" 'ext-ffi loaded \(CLI\) \| yes' "ext-ffi parsed"
has "$t/all.md" "ffi.enable \(CLI\) \| 'preload'" "ffi.enable parsed"
has "$t/all.md" '\$ codesign -dvvv --entitlements - "\$\(herd which-php\)"' "the issue's codesign command is recorded"
has "$t/all.md" '\$ php -i \| grep ffi.enable' "the issue's ffi command is recorded"
has "$t/all.md" 'FFI adapter \| PASS \(ran under: ffi\)' "ffi verdict"
has "$t/all.md" 'Process adapter \| PASS \(ran under: process\)' "process verdict"
has "$t/all.md" 'codesign -dvvv <installed Native core dylib>' "the Native core dylib's signature is recorded"
lacks "$t/all.md" "$HOME" "the home directory is not in the report"
has "$t/all.md" '[~]/Library/Application Support/Herd/bin/php84' "home shortened to ~"
[ "$(cat "$t/all.rc")" = 0 ] && ok "exit 0" || bad "exit 0"
has "$CALLS" '^php .*--cache-root=.* --model=base' "install goes to a scratch cache root"
[ ! -e "$HOME/.cache" ] && ok "nothing written under the home directory in release mode" || bad "wrote under HOME/.cache"
if ls "${TMPDIR:-/tmp}"/herd-check.* >/dev/null 2>&1; then bad "scratch directory left behind"; else ok "scratch directory removed"; fi

echo "== FFI refused, process works"
FAKE_FFI=fail FAKE_AUTO_USED=process run ffifail
has "$t/ffifail.md" 'Outcome row: B: .*auto chose: process' "outcome B names what auto chose"
has "$t/ffifail.md" 'FFI adapter \| FAIL \(adapter_unavailable' "ffi failure category shown"

echo "== process fails, FFI works"
FAKE_PROCESS=fail run procfail
has "$t/procfail.md" 'Outcome row: C:' "outcome C"

echo "== neither works"
FAKE_FFI=fail FAKE_PROCESS=fail FAKE_AUTO=fail run none
has "$t/none.md" 'Outcome row: D:' "outcome D"

echo "== failures that are not Herd's: E naming the category, never B/C/D"
FAKE_FFI=fail FAKE_FFI_CAT=model_load_failed FAKE_PROCESS=fail FAKE_PROCESS_CAT=model_load_failed run notherd
has "$t/notherd.md" 'Outcome row: E: .*ffi: model_load_failed; process: model_load_failed' "both adapters failing with model_load_failed is E"
lacks "$t/notherd.md" 'Outcome row: [BCD]' "no Herd verdict from model_load_failed"
FAKE_FFI=fail FAKE_FFI_CAT=platform_unsupported run rosetta
has "$t/rosetta.md" 'Outcome row: E: .*ffi: platform_unsupported' "platform_unsupported with a passing process adapter is E, not B"
FAKE_PROCESS=mismatch run mismatch
has "$t/mismatch.md" 'Outcome row: E: .*process: fixture-text-mismatch' "ok=yes match=no is E"
FAKE_FFI=fail FAKE_FFI_CAT=timeout run tmo
has "$t/tmo.md" 'Outcome row: E: .*ffi: timeout' "timeout is E"

echo "== FFI is switched off (ext-ffi not loaded): B says what was observed"
FAKE_FFI_OFF=1 FAKE_FFI=fail run ffioff
has "$t/ffioff.md" 'Outcome row: B: .*observed: ext-ffi loaded=no, ffi.enable=.0., so the FFI adapter is switched off here; this is not a signing refusal' "B names the observation"
has "$t/ffifail.md" 'observed: ext-ffi loaded, ffi.enable=.preload., FFI failed with adapter_unavailable' "B with FFI loaded names the category, not a bare refusal"

echo "== Herd's PHP older than 8.3"
FAKE_OLD=8.2.9 run oldphp
has "$t/oldphp.md" 'Outcome row: E: .*php-too-old: 8.2.9' "an old PHP is E with the version"
has "$t/oldphp.md" 'PHP_VERSION: .8.2.9.' "PHP_VERSION is printed"
lacks "$CALLS" 'probe.php' "nothing ran on an old PHP"

echo "== the install fails: no transcription is attempted"
FAKE_INSTALL=fail run noinstall
has "$t/noinstall.md" 'Outcome row: E:' "outcome E"
has "$t/noinstall.md" 'core_verification_failed' "the install error is in the report"
lacks "$CALLS" 'probe.php' "no probe ran after a failed install"

echo "== the probe itself breaks (exit 2, no RESULT line): incomplete, never a verdict on Herd"
FAKE_FFI=broken FAKE_PROCESS=broken run broken
has "$t/broken.md" 'Outcome row: E: .*no result for: ffi\(exit 2\) process\(exit 2\)' "outcome E, not D"
lacks "$t/broken.md" 'Outcome row: [BCD]' "no adapter verdict from a broken probe"
FAKE_FFI=broken run onebroken
has "$t/onebroken.md" 'Outcome row: E:' "one broken probe is E, not B"

echo "== a composer that exits 0 and installs nothing"
mkdir "$t/nocomposer"
printf '#!/bin/sh\necho wrapper script\n' > "$t/nocomposer/composer"; chmod +x "$t/nocomposer/composer"
rm -rf "$t/emptysdk"; mkdir -p "$t/emptysdk/src" "$t/emptysdk/bin" "$t/emptysdk/resources"; echo '{}' > "$t/emptysdk/composer.json"; echo '{}' > "$t/emptysdk/resources/core-pin.json"
HERD_CHECK_SDK=$t/emptysdk PATH="$t/nocomposer:$PATH" run nocomp
has "$t/nocomp.md" 'composer did not produce vendor/autoload.php' "a silent composer is caught"
has "$t/nocomp.md" 'Outcome row: E:' "outcome E when the SDK cannot be prepared"

echo "== run from outside the checkout (xtask finds the root from its cwd)"
( cd "$t" && : > "$CALLS" && bash "$script" --wav "$t/jfk.wav" --out "$t/outside.md" --core-dir "$t/core" > /dev/null 2>&1 )
has "$CALLS" "cwd=$repo\$" "xtask ran inside the checkout"
has "$t/outside.md" 'Outcome row: A' "pre-release run from another directory works"

echo "== no fixture"
bash "$script" --wav "$t/missing.wav" --out "$t/nowav.md" > /dev/null 2>&1
has "$t/nowav.md" 'Outcome row: E: .*no-fixture' "a missing fixture is outcome E"

echo "== pre-release: --core-dir"
run pre --core-dir "$t/core"
has "$t/pre.md" 'Outcome row: A' "outcome A in pre-release mode"
has "$CALLS" '^xtask core fetch' "xtask core fetch ran"
has "$CALLS" '^xtask release dev-release --lib-dir .*/core --out ' "dev-release ran against the core dir"
has "$CALLS" '^mirror --core-dir ' "the mirror was started"
has "$CALLS" 'install pin=.*/release/core-pin.json mirror=http://127.0.0.1:9 ' "the pin and the mirror reach the install"

echo "== relative --core-dir, and --model other than base reaches xtask core fetch"
( cd "$t" && : > "$CALLS" && bash "$script" --wav "$t/jfk.wav" --out "$t/rel.md" --core-dir core --model small > /dev/null 2>&1 )
has "$t/rel.md" 'Outcome row: A' "a relative --core-dir works"
has "$CALLS" "^xtask release dev-release --lib-dir $t/core " "the core dir reached xtask as an absolute path"
has "$CALLS" '^xtask core fetch --model small' "--model small is passed to xtask core fetch"
run basefetch --core-dir "$t/core"
lacks "$CALLS" 'core fetch --model' "no --model flag for base"

echo "== release mode without a pin"
rm "$t/sdk/resources/core-pin.json"
run nopin
has "$t/nopin.md" 'no .php/resources/core-pin.json' "the missing pin is explained"
has "$t/nopin.md" 'Outcome row: E:' "outcome E without a pin"
echo '{}' > "$t/sdk/resources/core-pin.json"

echo "== dry run"
: > "$CALLS"
bash "$script" --dry-run --out "$t/dry.md" > "$t/dry.out" 2>&1
has "$t/dry.md" 'dry run: yes' "report says dry run"
has "$t/dry.md" 'not executed' "steps listed as not executed"
[ ! -s "$CALLS" ] && ok "a dry run calls nothing" || { bad "a dry run called: $(cat "$CALLS")"; }
: > "$CALLS"
bash "$script" --dry-run --core-dir "$t/core" --out "$t/dry2.md" > /dev/null 2>&1
has "$t/dry2.md" 'xtask release dev-release' "dry run lists the pre-release steps"
[ ! -s "$CALLS" ] && ok "a pre-release dry run calls nothing" || bad "a pre-release dry run called: $(cat "$CALLS")"

echo "== refusals"
env -u HERD_CHECK_ALLOW_NON_DARWIN bash "$script" --out "$t/x.md" > "$t/x.out" 2>&1
[ $? = 2 ] && ok "a non-Mac is refused (exit 2)" || bad "a non-Mac must exit 2"
mkdir "$t/nobin"
PATH="$t/nobin:/usr/bin:/bin" bash "$script" --out "$t/y.md" > "$t/y.out" 2>&1
[ $? = 2 ] && has "$t/y.out" "no 'herd' on PATH" "no herd on PATH is refused (exit 2)" || bad "no herd must exit 2"
bash "$script" --nonsense > /dev/null 2>&1
[ $? = 2 ] && ok "an unknown option is a usage error" || bad "unknown option must exit 2"
bash "$script" --core-dir "$t/nope" --wav "$t/jfk.wav" --out "$t/z.md" > "$t/z.out" 2>&1
[ $? = 2 ] && has "$t/z.out" 'has no ' "a bad --core-dir is refused" || bad "a bad --core-dir must exit 2"

echo "== probe.php against the real SDK (failure path: no core is installed)"
if "$php_bin" -r 'exit(extension_loaded("json") ? 0 : 1);' 2>/dev/null && command -v composer >/dev/null 2>&1; then
  mkdir -p "$t/realsdk" && cp -R "$repo/php/src" "$repo/php/bin" "$repo/php/composer.json" "$t/realsdk/"
  [ -d "$repo/php/resources" ] && cp -R "$repo/php/resources" "$t/realsdk/"
  if (cd "$t/realsdk" && HOME=$real_home composer install --no-dev --no-interaction --quiet > "$t/composer.out" 2>&1); then
    "$php_bin" "$here/probe.php" "$t/realsdk" process "$t/jfk.wav" base "$t/cache" > "$t/probe.out" 2>&1
    rc=$?
    [ "$rc" = 1 ] && ok "probe.php exits 1 on a failure" || bad "probe.php exit was $rc"
    has "$t/probe.out" '^RESULT requested=process used=- ok=no match=no category=[a-z_]+$' "probe.php prints a RESULT line with the SDK's category"
    has "$t/probe.out" '^\{.*"ok":false.*"category":"' "probe.php prints the JSON line"
    "$php_bin" "$here/probe.php" > /dev/null 2>&1
    [ $? = 2 ] && ok "probe.php with no arguments is a usage error" || bad "probe.php usage exit"
  else
    echo "skip composer install failed: $(head -c 300 "$t/composer.out")"
    [ "${CI:-}" != true ] || bad "composer install failed in CI"
  fi
else
  echo "skip no composer or no php with ext-json (probe.php's real-SDK check not run)"
  [ "${CI:-}" != true ] || bad "composer or php missing in CI"
fi
"$php_bin" -l "$here/probe.php" > /dev/null 2>&1 && ok "probe.php lints" || bad "probe.php does not lint"

echo
[ "$failed" = 0 ] && echo "all passed" || { echo "$failed failed"; exit 1; }
