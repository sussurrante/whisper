#!/bin/sh
# Expects `cargo check` to FAIL, and the errors to say the item/module is not public.
set -u
cd "$(dirname "$0")/../compile_fail" || exit 2
out=$(cargo check 2>&1); status=$?
printf '%s\n' "$out" > ../logs/compile_fail.log
[ "$status" -ne 0 ] || { echo "UNEXPECTED: compiled"; exit 1; }
printf '%s' "$out" | grep -q 'no `TranscriptionProvider` in `ai`' || { echo "missing 'no TranscriptionProvider in ai' error"; exit 1; }
printf '%s' "$out" | grep -q 'could not find `provider` in `ai`' || { echo "missing 'module provider is private' error"; exit 1; }
echo "OK: the transcription provider trait is not nameable from outside the framework"
