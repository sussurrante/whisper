set -x
apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq qemu-user libgomp1 >/dev/null 2>&1
cd /w/q8
./avx
qemu-x86_64 -cpu Nehalem ./avx; echo "control rc=$?"
qemu-x86_64 -cpu Haswell ./avx; echo "haswell rc=$?"
for v in off libomp; do
echo "== $v dlopen only"; qemu-x86_64 -cpu Nehalem ./dl ../target-$v/release/libwsp_native.so; echo rc=$?
echo "== $v dlopen + wsp_info"; qemu-x86_64 -cpu Nehalem ./dl ../target-$v/release/libwsp_native.so 1; echo rc=$?
echo "== $v CLI info"; qemu-x86_64 -cpu Nehalem ../target-$v/release/wsp info; echo rc=$?
echo "== $v CLI transcribe tiny"; qemu-x86_64 -cpu Nehalem ../target-$v/release/wsp transcribe --model ../models/ggml-tiny.bin --options '{"threads":2}' ../fixtures/en_clean.wav | head -c 200; echo rc=$?
echo "== $v CLI info Haswell"; qemu-x86_64 -cpu Haswell ../target-$v/release/wsp info | head -c 150; echo
done
