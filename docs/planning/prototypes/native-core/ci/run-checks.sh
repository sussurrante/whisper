#!/usr/bin/env bash
# Runs spike checks 1-5 on one target. Usage: ci/run-checks.sh <label> <php-binary>
# Expects: target/release/{wsp,examples/rustlib,libwsp_native.*}, models/, fixtures/
set -uo pipefail
L=$1; PHP=$2; R=results/$L; mkdir -p "$R"
case "$(uname)" in Darwin) EXT=dylib;; *) EXT=so;; esac
mkdir -p vendor/wsp/lib && cp target/release/libwsp_native.$EXT vendor/wsp/lib/
LIB=vendor/wsp/lib/libwsp_native.$EXT
H="$PHP php/harness.php $LIB"
O='{"threads":4}'

{ echo "== php"; $PHP -v | head -1; $PHP -m | grep -i ffi || echo "NO ext-ffi"; $PHP -r 'echo "sapi=", PHP_SAPI, " ffi.enable=", ini_get("ffi.enable"), PHP_EOL;'
  echo "== sizes"; ls -l target/release/wsp $LIB
  echo "== deps"; if [ "$EXT" = dylib ]; then otool -L $LIB target/release/wsp; else ldd $LIB; ldd target/release/wsp; fi
  if [ "$EXT" = dylib ]; then
    echo "== codesign php"; codesign -dvvv "$(command -v $PHP)" 2>&1 | grep -Ei 'identifier|flags|runtime|teamidentifier|signature' || true
    PHPREAL=$(readlink -f "$(command -v $PHP)"); echo "php real path: $PHPREAL"; codesign -dvvv "$PHPREAL" 2>&1 | grep -Ei 'flags|runtime|teamidentifier|signature' || true
    codesign -d --entitlements - "$PHPREAL" 2>&1 | tail -5 || true
    echo "== codesign cdylib"; codesign -dvvv $LIB 2>&1 | grep -Ei 'flags|signature|teamidentifier' || true
  fi
} > "$R/env.txt" 2>&1

# 1+2: load + info + identity across paths
$H info > "$R/info.json" 2>"$R/info.err"; echo "info rc=$?" >> "$R/env.txt"
target/release/wsp info > "$R/info-cli.json"
for fx in fixtures/en_clean.wav fixtures/en_clean_44k_stereo.mp3; do
  n=$(basename "$fx" | tr . _)
  target/release/examples/rustlib models/ggml-base.bin "$fx" "$O" > "$R/id-$n-rust.json" 2>/dev/null
  target/release/wsp transcribe --model models/ggml-base.bin --options "$O" "$fx" > "$R/id-$n-cli.json" 2>"$R/id-$n-cli.stderr"
  $H path   models/ggml-base.bin "$fx" "$O" > "$R/id-$n-ffipath.json" 2>"$R/id-$n-ffipath.err"
  $H buffer models/ggml-base.bin "$fx" "$O" > "$R/id-$n-ffibuf.json" 2>"$R/id-$n-ffibuf.err"
  python3 compare.py "$R"/id-$n-*.json > "$R/id-$n.cmp"; echo "identity $n rc=$?" >> "$R/summary.txt"
done
$H samples models/ggml-base.bin fixtures/en_clean.f32 "$O" > "$R/id-samples-ffi.json" 2>/dev/null
python3 compare.py "$R/id-en_clean_wav-rust.json" "$R/id-samples-ffi.json" >> "$R/id-en_clean_wav.cmp"; echo "identity samples rc=$?" >> "$R/summary.txt"
# 2: abort
$H abort models/ggml-base.bin fixtures/en_long_3m.wav "$O" > "$R/abort.json" 2>"$R/abort.err"; echo "abort rc=$?" >> "$R/summary.txt"
# 3: leak (200 runs, tiny)
for v in none reuse fresh cdata; do
  $H leak models/ggml-tiny.bin fixtures/en_clean.wav "${LEAK_OPTS:-$O}" $v 200 > "$R/leak-php-$v.jsonl" 2>"$R/leak-php-$v.err"; echo "leak $v rc=$?" >> "$R/summary.txt"
done
# thread oversubscription sweep (base, en_clean)
for t in 1 2 4 8; do
  target/release/wsp transcribe --model models/ggml-base.bin --options "{\"threads\":$t}" fixtures/en_clean.wav 2>/dev/null \
    | python3 -c "import json,sys; d=json.load(sys.stdin); print(json.dumps({'threads':$t,'infer_ms':d['diag']['infer_ms'],'text':d['result']['text']}))" >> "$R/threads.jsonl"
done
# 5: load costs
for m in models/ggml-base.bin models/ggml-large-v3-turbo.bin; do
  for i in 1 2 3; do echo "{\"model\":\"$(basename $m)\",\"load\":$(target/release/wsp load --model $m)}" >> "$R/load.jsonl"; done
done
cat "$R/summary.txt"
