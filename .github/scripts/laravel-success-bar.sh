#!/usr/bin/env bash
# The v1 success bar (#46, B19; the Artisan commands #47) on a fresh Laravel app:
#   composer require ... ; php artisan whisper:install ; Transcription::fromStorage('x.mp3')->generate(provider: 'whisper')
#
# Nothing is released yet, so the Native core comes from a release this script makes of the build in
# $CORE_DIR (`xtask release dev-release`: scratch, never published), served with the models by the
# fake mirror; the pin is handed to the SDK through SUSSURRANTE_WHISPER_TEST_PIN (a file under the
# temp directory, the only override the SDK has). The app is a fresh `composer create-project`,
# with the two monorepo packages as path repositories. No config/ai.php edit, no provider listing.
#
# Env: CORE_DIR (built cdylib + CLI + xtask + mirror; default target/debug), ADAPTER (auto|ffi|process,
# default auto), LARAVEL (a version constraint for laravel/laravel, default the newest),
# KEEP=1 keeps the scratch directory. Needs ffmpeg (makes x.mp3 from the cached jfk.wav), composer, php.
set -euo pipefail

repo=$(cd "$(dirname "$0")/../.." && pwd)
core=${CORE_DIR:-$repo/target/debug}
adapter=${ADAPTER:-auto}
cache=${SUSSURRANTE_WHISPER_CACHE_DIR:-$HOME/.cache/sussurrante-whisper}
work=$(mktemp -d)
mirror_pid=
cleanup() {
  [ -n "$mirror_pid" ] && kill "$mirror_pid" 2>/dev/null || true
  [ "${KEEP:-0}" = 1 ] && echo "kept $work" || rm -rf "$work"
}
trap cleanup EXIT

echo "== a release of the built core, scratch"
"$core/xtask" release dev-release --lib-dir "$core" --out "$work/release" | tee "$work/release.txt"
pin=$(sed -n 's/^pin=//p' "$work/release.txt")

echo "== the fake mirror"
"$core/mirror" --core-dir "$work/release" > "$work/mirror.log" 2>&1 &
mirror_pid=$!
for _ in $(seq 1 50); do grep -q '^listening ' "$work/mirror.log" && break; sleep 0.2; done
url=$(sed -n 's/^listening //p' "$work/mirror.log" | head -1)
[ -n "$url" ] || { cat "$work/mirror.log"; echo "the mirror did not start"; exit 1; }
echo "mirror at $url"

echo "== a fresh Laravel app"
cd "$work"
composer create-project laravel/laravel app ${LARAVEL:+"^$LARAVEL"} --no-interaction --prefer-dist --no-scripts --quiet
cd app
composer config --no-interaction minimum-stability dev
composer config --no-interaction prefer-stable true
for pkg in php:sussurrante/whisper laravel:sussurrante/whisper-laravel; do
  dir=${pkg%%:*}; name=${pkg#*:}
  composer config --no-interaction --json "repositories.$dir" "{\"type\":\"path\",\"url\":\"$repo/$dir\",\"options\":{\"symlink\":true,\"versions\":{\"$name\":\"1.0.0\"}}}"
done
composer require --no-interaction --no-scripts sussurrante/whisper-laravel:@dev 2>&1 | tail -5
cp .env.example .env
php artisan key:generate --ansi >/dev/null
php artisan package:discover --ansi | grep -i "whisper\|ai"
{
  echo "WHISPER_MIRROR=$url"
  echo "HF_ENDPOINT=$url"
  echo "WHISPER_ADAPTER=$adapter"
} >> .env
if grep -q "whisper" config/ai.php 2>/dev/null; then echo "config/ai.php must not mention whisper"; exit 1; fi

echo "== php artisan whisper:install (twice: it is idempotent)"
export SUSSURRANTE_WHISPER_TEST_PIN=$pin
php artisan whisper:install --no-interaction
php artisan whisper:install --no-interaction
test -f storage/whisper/.gitignore

echo "== x.mp3 in the default disk"
ffmpeg -v error -y -i "$cache/fixtures/jfk.wav" -ac 1 -ar 16000 storage/app/private/x.mp3

echo "== Transcription::fromStorage('x.mp3')->generate(provider: 'whisper')"
out=$(php artisan tinker --no-interaction --execute="\$r = Laravel\\Ai\\Transcription::fromStorage('x.mp3')->generate(provider: 'whisper'); echo json_encode(['class' => get_class(\$r), 'text' => \$r->text, 'language' => \$r->language, 'segments' => count(\$r->segments), 'seconds' => \$r->usage->audioSeconds, 'adapter' => app(Sussurrante\\Whisper\\Whisper::class)->adapter()]);")
echo "$out"
echo "$out" | grep -q 'WhisperTranscriptionResponse'
echo "$out" | grep -qi 'ask not what your country can do for you'
echo "$out" | grep -q '"language":"en"'
if [ "$adapter" != auto ]; then echo "$out" | grep -q "\"adapter\":\"$adapter\""; fi
echo "== php artisan whisper:models, whisper:transcribe, whisper:doctor (#47)"
php artisan whisper:models --no-interaction | tee models.txt
grep -Eq '\| base +\| present' models.txt
php artisan whisper:transcribe storage/app/private/x.mp3 --no-interaction | tee transcribe.txt
grep -qi 'ask not what your country can do for you' transcribe.txt
php artisan whisper:transcribe storage/app/private/x.mp3 --json --no-interaction | grep -q '"language": "en"'
# doctor exits 0 on a healthy host, and says what it cannot see.
php artisan whisper:doctor --no-interaction | tee doctor.txt
grep -q "can't see FPM's php.ini" doctor.txt
if grep -q 'below the requested' doctor.txt; then echo "doctor warned about threads on a host with no cap"; exit 1; fi
php artisan whisper:doctor --json --no-interaction | grep -q '"status": "ok"\|"status": "warn"'
# A host cap (OMP_THREAD_LIMIT) lowers the effective thread count: doctor warns, names the cause, exits 0.
WHISPER_THREADS=4 OMP_THREAD_LIMIT=1 php artisan whisper:doctor --no-interaction | tee doctor-capped.txt
grep -q 'below the requested 4' doctor-capped.txt
grep -q 'OMP_THREAD_LIMIT=1' doctor-capped.txt
# A fail condition exits 1: an empty cache root has neither core nor model.
if WHISPER_CACHE_ROOT="$work/empty-cache" php artisan whisper:doctor --no-interaction > doctor-fail.txt; then echo "doctor must exit 1 with no core"; cat doctor-fail.txt; exit 1; fi
grep -q 'fail' doctor-fail.txt
echo "success bar reached (adapter=$adapter)"
