cd /w/q8
for c in Nehalem SandyBridge Haswell; do echo "control $c:"; qemu-x86_64 -cpu $c ./avx 2>&1 | grep -v warning; echo "rc=${PIPESTATUS[0]}"; done
